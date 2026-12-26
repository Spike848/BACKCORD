//! Settings, with its Discord look: a card over the dimmed window, the
//! sections down its left under the account and a search, in the groups and
//! the order of Discord's own settings and BACKCORD's after them (Account
//! folding its three pages under it, as Discord's own sidebar does), which
//! build this is at their foot, and the chosen section's page on the right under its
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
pub mod colour_themes;
pub mod keybinds;
mod pages;
mod search;
#[cfg(test)]
pub use search::{index, met};
mod theme_parts;
mod theme_preview;
mod theme_reads;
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
pub use pages::FamilyEvent;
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
#[cfg(test)]
pub use pages::accessibility;
pub use pages::apply_av;
pub use pages::apply_local_decoration;
pub use pages::batches;
#[cfg(test)]
pub use pages::blocked_matching;
pub use pages::chat_extras_page;
pub use pages::localedit;
pub use pages::look_plugins;
pub use pages::message_size;
pub use pages::people_plus;
#[cfg(test)]
pub use pages::plugin_homes;
pub use pages::presence_plugins;
pub use pages::profile_plugins;
pub use pages::purge_plugins;
pub use pages::risky_plugins::{
    ANCHOR_PERSON, FOLLOW_ME_PEOPLE, Job as RiskyJob, Risky, SHARE_BAN_PEOPLE, idle_shares_notice,
    is_on as risky_on, risky_text, run_job as run_risky_job, set_text as set_risky_text,
};
pub use pages::sendguard_settings;
pub use pages::timed_messages;
pub use pages::tool_plugins::{self, Job as ToolJob, run_job as run_tool_job};
pub(crate) use pages::{People, listed_person, mark_person, notify_menus, notify_rules, quiet_now};
pub(crate) use pages::{Tweak, auto_theme, auto_theme_due, clean_name, within_minutes};
pub use pages::{
    app_pictures, auto_bump, auto_delete, auto_voice_status, blocked_pictures, custom_activity,
    emulate_platform, fake_nitro, language, network, relationship_notifier,
};
pub use pages::{
    apply_compose_plus, apply_composing, apply_profile_plugins, apply_quick_tools, scheduled_list,
};
pub use pages::{apply_server_plugins, server_plugins};
pub use pages::{ignored_activities, music_presence};
macro_rules! batch_pages {
    ([$($batch:ident $page:ident [$($work:ident)?] $dialog:ident $on:ident $text:ident,)*]) => {
        // Each batch of plug-ins' page (`plugin_batches.rs`).
        $(pub use pages::$page;)*
    };
}
plugin_batches!(batch_pages);
pub mod voice;

use crate::widgets::scroll_view;
use backcord_core::application::{
    Action, AppState, BillingInput, BoostQuestion, DataInput, FamilyInput, InventoryInput,
    LinkedInput, SecurityInput,
};
use backcord_core::name_search::fold;
use backcord_core::new_tags::{self, Page as NewPage};
use iced::{
    Alignment, Color, Element, Length, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::{
    app::Message,
    controls::{self, bar},
    ctx::{self, Ctx, Cx, Focus, Request, Screen},
    dialog,
    fonts::BOLD,
    form,
    pictures::Icon,
    slot::{Closes, Why},
    theme::Theme,
};

use appearance::Editor;
pub use appearance::Event as ThemeEvent;
#[cfg(test)]
pub use theme_preview::LINGER;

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

/// Whether the camera Voice & video tries is still opening.
pub fn camera_opening(settings: &Settings) -> bool {
    settings
        .voice
        .camera
        .as_ref()
        .is_some_and(|(camera, _)| camera.opening())
}

/// What a theme editor's change sends.
#[cfg(test)]
pub fn appearance_event(event: ThemeEvent) -> Message {
    Message::Settings(Event::Theme(event))
}

/// How far the card sits in from the window's edges, less in a window with
/// no room to spare ([`margin`]), and the sections' column's width.
const MARGIN: f32 = 72.0;
const LEAST_MARGIN: f32 = 12.0;
/// The card's height up to which a short window's margin gives way.
const TALL: f32 = 616.0;
const NAV: f32 = 266.0;
/// The narrowest window a page has its whole width in.
const BESIDE: f32 = NAV + form::COLUMN + 2.0 * form::PAGE_SIDE;

/// How far the card sits in from the edges of `window`: a small or a
/// zoomed one gives the page its room first.
pub(crate) fn margin(window: iced::Size) -> f32 {
    let across = (window.width - BESIDE) / 2.0;
    let down = (window.height - TALL) / 2.0;
    across.min(down).clamp(LEAST_MARGIN, MARGIN)
}

/// Whether a page has less than its whole width in `window`.
pub(crate) fn narrow(window: iced::Size) -> bool {
    window.width - 2.0 * margin(window) < BESIDE - 0.5
}

/// How wide a page's own part is in `window`.
pub(crate) fn page_room(window: iced::Size) -> f32 {
    let page = window.width - 2.0 * margin(window) - NAV - 2.0 * form::PAGE_SIDE;
    page.clamp(0.0, form::COLUMN)
}

/// A section's row in the column, a folded group's page's, the page's
/// header over it.
const NAV_ROW: f32 = 40.0;
/// The column's head: the avatar, what's around it, and the room its name
/// has beside it.
const HEAD_FACE: f32 = 48.0;
const HEAD_LEFT: f32 = 24.0;
const HEAD_RIGHT: f32 = 16.0;
const HEAD_GAP: f32 = 12.0;
const HEAD_NAME: f32 = NAV - HEAD_LEFT - HEAD_FACE - HEAD_GAP - HEAD_RIGHT;
const NAV_LEAF: f32 = 34.0;
const HEADER: f32 = 48.0;
/// The search's field, and the page's scrollable.
pub const SEARCH: &str = "settings-search";
const PAGE: &str = "settings-page";

/// One of Settings' sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// Account Info: the account's card, username, email, phone, age
    /// group, and disabling or deleting it.
    Account,
    /// The password and two-factor authentication.
    PasswordSecurity,
    /// The Discord account's standing and violations.
    AccountStatus,
    /// The devices signed in to the Discord account.
    Devices,
    /// A parent's account and a teen's linked, and the week's activity.
    FamilyCenter,
    /// Nitro, Subscriptions and Billing (`pages/billing.rs`).
    Nitro,
    Subscriptions,
    Billing,
    Voice,
    /// Chat, as Discord names it.
    Messages,
    Notifications,
    /// Streamer Mode: Stream Proof's switch and options.
    StreamerMode,
    /// Reduced motion, contrast, colours, spacing and zoom.
    Accessibility,
    Discord,
    Advanced,
    Security,
    /// Themes: the themes, colours, corners, background and menus.
    Appearance,
    /// What costs drawing: the title bar and profiles' extras.
    Performance,
    Games,
    /// Content & Social: who can send DMs and friend requests, spam and
    /// media filters, and who sees the full profile.
    Privacy,
    /// Data & Privacy: what Discord does with the account's data.
    DataPrivacy,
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
            Section::Devices => "devices",
            Section::FamilyCenter => "family-center",
            Section::Nitro => "nitro",
            Section::Subscriptions => "subscriptions",
            Section::Billing => "billing",
            Section::StreamerMode => "streamer-mode",
            Section::DataPrivacy => "data-privacy",
            Section::Voice => "voice",
            Section::Messages => "messages",
            Section::Notifications => "notifications",
            Section::Accessibility => "accessibility",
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
            Section::Devices => backcord_iced_kit::i18n::tr("Devices"),
            Section::FamilyCenter => backcord_iced_kit::i18n::tr("Family Center"),
            Section::Nitro => backcord_iced_kit::i18n::tr("Nitro"),
            Section::Subscriptions => backcord_iced_kit::i18n::tr("Subscriptions"),
            Section::Billing => backcord_iced_kit::i18n::tr("Billing"),
            Section::StreamerMode => backcord_iced_kit::i18n::tr("Streamer Mode"),
            Section::DataPrivacy => backcord_iced_kit::i18n::tr("Data & Privacy"),
            Section::Voice => backcord_iced_kit::i18n::tr("Voice & Video"),
            Section::Messages => backcord_iced_kit::i18n::tr("Chat"),
            Section::Notifications => backcord_iced_kit::i18n::tr("Notifications"),
            Section::Accessibility => backcord_iced_kit::i18n::tr("Accessibility"),
            Section::Discord => backcord_iced_kit::i18n::tr("Blocked accounts"),
            Section::Advanced => backcord_iced_kit::i18n::tr("Advanced"),
            Section::Security => backcord_iced_kit::i18n::tr("Security"),
            Section::Appearance => backcord_iced_kit::i18n::tr("Themes"),
            Section::Performance => backcord_iced_kit::i18n::tr("Performance"),
            Section::Games => backcord_iced_kit::i18n::tr("Registered Games"),
            Section::Privacy => backcord_iced_kit::i18n::tr("Content & Social"),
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
            Section::Devices => Icon::Smartphone,
            Section::FamilyCenter => Icon::Users,
            Section::Nitro => Icon::Gem,
            Section::Subscriptions => Icon::Calendar,
            Section::Billing => Icon::FileDocument,
            Section::StreamerMode => Icon::Video,
            Section::DataPrivacy => Icon::ShieldUser,
            Section::Voice => Icon::Mic,
            Section::Messages => Icon::MessageCircle,
            Section::Notifications => Icon::Bell,
            Section::Accessibility => Icon::Eye,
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
                "Appearance",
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
                "Privacy & Safety",
            ],
            Section::DataPrivacy => &[
                "How Discord Uses My Data",
                "Request all of my data",
                "Privacy & Safety",
            ],
            // The names these had here before Discord's.
            Section::Messages => &["Messages"],
            Section::Games => &["Game Activity"],
            Section::StreamerMode => &["Stream Proof"],
            Section::About => &["What's New"],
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

    /// What a search finds it by besides its title, in English: settings
    /// named apart from it, and Activities & Authorizations, the name
    /// Connections and Authorized Apps go by together.
    fn other_names(self) -> impl Iterator<Item = &'static str> {
        self.terms()
            .iter()
            .copied()
            .chain(LINKED_PAGES.contains(&self).then_some(LINKED))
    }

    /// Whether a word of its title starts with `query`, folded: what's
    /// typed is the page's own name.
    fn named(self, query: &str) -> bool {
        let title = fold(self.title());
        title.starts_with(query) || title.contains(&format!(" {query}"))
    }
}

/// Discord's Connections and Authorized Apps, by the name BACKCORD's search
/// finds both with.
const LINKED: &str = "Activities & Authorizations";
const LINKED_PAGES: [Section; 2] = [Section::Connections, Section::AuthorizedApps];
/// The pages of what the account pays for, which share a dialog.
const BILLING_PAGES: [Section; 3] = [Section::Nitro, Section::Subscriptions, Section::Billing];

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

/// The column's groups and their sections, as Discord's settings group and
/// order them, then BACKCORD's own. The first group starts with Account and
/// its pages.
const GROUPS: [(&str, &[Section]); 6] = [
    (
        "User Settings",
        &[
            Section::Account,
            Section::PasswordSecurity,
            Section::AccountStatus,
            Section::FamilyCenter,
            Section::AuthorizedApps,
            Section::Devices,
            Section::Connections,
            Section::Clips,
            Section::Privacy,
            Section::DataPrivacy,
        ],
    ),
    (
        "Billing Settings",
        &[
            Section::Nitro,
            Section::ServerBoost,
            Section::Subscriptions,
            Section::GiftInventory,
            Section::Billing,
        ],
    ),
    (
        "App Settings",
        &[
            Section::Appearance,
            Section::Accessibility,
            Section::Voice,
            Section::Messages,
            Section::Notifications,
            Section::Keybinds,
            Section::Language,
            Section::StreamerMode,
            Section::Advanced,
        ],
    ),
    (
        "Activity Settings",
        &[Section::ActivityPrivacy, Section::Games, Section::Overlay],
    ),
    (
        "BACKCORD",
        &[
            Section::Performance,
            Section::Security,
            Section::Discord,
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
    /// The word typed to confirm Delete my messages in servers.
    pub servers_word: String,
    /// What its list of servers is searched for.
    pub servers_find: String,
    /// The word typed to confirm a mass action of Friends Remover,
    /// Relationship Pruner, Group Kicker or Purge Messages.
    pub mass_word: String,
    pub query: String,
    /// What the search can find, made a page at a time and kept while
    /// they're open, the next page on its way, and what it finds.
    index: Option<search::Index>,
    gathering: Option<iced::task::Handle>,
    found: search::Found,
    /// Where on the page the setting the search went to is, and since when
    /// it's lit.
    lit: Option<(iced::Rectangle, std::time::Instant)>,
    /// The plug-in the search went to, by its name: its card is lit in
    /// place of a band across the page.
    marked: Option<String>,
    /// How Notifications' test went.
    pub notice_test: Option<NoticeTest>,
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
    /// Themes' Customize your theme while it's open: the window shows its
    /// blend, kept only once it's applied.
    blend: Option<colour_themes::Draft>,
    preview: Option<Theme>,
    /// Voice's state while it shows: the push-to-talk key being recorded,
    /// the camera being tried, the gate's meter, the entrance sounds.
    pub voice: voice::Voice,
    /// Game Activity's draft of a game.
    pub game: pages::GameDraft,
    /// The Clips Gallery's clips, as last read from their folder.
    pub clip_list: Vec<backcord_core::clips::Saved>,
    /// How many times they were asked for, and whether the last is still
    /// being read.
    pub clips_asked: u64,
    pub clips_listing: bool,
    /// The clip being edited, in place of the Clips page's list.
    pub clip_editor: Option<pages::ClipEditor>,
    /// Why the last clip chosen couldn't be opened to edit, or deleted.
    pub clip_note: Option<String>,
    /// The clip whose Delete is being asked about.
    pub clip_asking: Option<std::path::PathBuf>,
    /// Why the last file chosen for a sound wasn't taken.
    pub sound_note: Option<String>,
    /// The keybind being recorded, and the keys pressed so far.
    pub record: Option<keybinds::Recording>,
    /// How many people blocked the Discord page lists, and its search.
    pub blocked_shown: usize,
    pub blocked_search: String,
    /// Security's App Lock: a new password as it's typed.
    pub lock_password: String,
    /// The current one, asked for to change it or to turn App Lock off, and
    /// whether what was written there wasn't it.
    pub lock_current: String,
    pub lock_refused: bool,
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
    /// Content & Social asks whether allowing DMs or not goes for the
    /// servers joined already: what was chosen, while it asks.
    pub dms_question: Option<bool>,
    /// Account Info asks what goes with the account signing out.
    pub signing_out: bool,
    /// Account Info shows the email and the phone in full, not masked.
    pub reveal_email: bool,
    pub reveal_phone: bool,
    /// What Family Center's page keeps of its own while it shows.
    family: pages::FamilyView,
    /// The QR code of the authenticator app's secret being set up, or of
    /// Family Center's code, made once for its address.
    qr: std::cell::RefCell<Option<(String, iced::advanced::image::Handle, f32)>>,
    /// The account's name in its display name style, as the column's head
    /// and Account Info draw it, each at its size.
    names: std::cell::RefCell<Vec<OwnName>>,
    /// Server Boost's search for the server a boost goes to.
    pub boost_search: String,
    /// Plugins' search, by name and what each does.
    pub plugin_search: String,
    /// Which cards Plugins shows: all, those on or those off.
    pub plugin_filter: PluginFilter,
    /// The plugin whose card shows what it does, by its name.
    pub plugin_info: Option<String>,
    /// Load Plugin's outcome: the plug-in's id, or why it didn't load.
    pub plugin_note: Option<Result<String, String>>,
    /// The plug-in file work under way, off the window's thread.
    pub plugin_busy: Option<PluginWork>,
    /// The custom plug-in whose card asks whether to remove it, by its id.
    pub plugin_leaving: Option<String>,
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
        if form::is_listing() {
            return None;
        }
        let mut kept = self.qr.borrow_mut();
        if kept.as_ref().is_none_or(|(shown, ..)| shown != address) {
            *kept = crate::signin::qr_code(address)
                .map(|(code, side)| (address.to_owned(), code, side));
        }
        kept.as_ref().map(|(_, code, side)| (code.clone(), *side))
    }
}

/// The account's name drawn in its style at a size: what it was drawn from,
/// the font system's version among it (a font loaded since draws it again)
/// and whether the theme is dark, and the picture.
struct OwnName {
    name: String,
    key: (
        backcord_core::chat::NameStyle,
        u32,
        iced::advanced::graphics::text::Version,
        bool,
    ),
    picture: crate::paint::NamePicture,
}

/// How sending a test notification went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTest {
    Sent,
    /// Windows has BACKCORD's notifications turned off.
    Off,
    /// Nothing here shows notifications.
    Missing,
}

/// How long the setting a search went to stays lit.
const LIT: std::time::Duration = std::time::Duration::from_millis(1200);

/// Which of the plugins Plugins shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PluginFilter {
    #[default]
    All,
    On,
    Off,
}

impl PluginFilter {
    pub const ALL: [PluginFilter; 3] = [PluginFilter::All, PluginFilter::On, PluginFilter::Off];

    /// Whether it shows a plugin that is `on` or not.
    pub fn shows(self, on: bool) -> bool {
        match self {
            PluginFilter::All => true,
            PluginFilter::On => on,
            PluginFilter::Off => !on,
        }
    }
}

/// Custom Plugins' file work, while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginWork {
    Installing,
    /// The plug-in going, by its id.
    Removing(String),
}

/// Installs a plug-in from its file, off the window's thread, telling
/// [`Event::PluginPicked`] how it went.
pub fn install_plugin(path: std::path::PathBuf) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || backcord_core::plugins::install(&path))
                .await
                .unwrap_or_else(|error| Err(error.to_string()))
        },
        |done| Message::Settings(Event::PluginPicked(done)),
    )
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
    /// The next page is laid out for the search ([`Settings::gathers`]).
    Gather,
    /// A setting the search found, by its page and its name there: the
    /// page, scrolled to it; a plug-in it found, in the same way; the best
    /// match, on Enter; and the same words looked for among the plugins.
    Find(Section, String),
    FindCard(search::Card),
    FindFirst,
    /// The page scrolled to it, and where on it it is; and its light out,
    /// unless another was lit since.
    Landed(iced::Rectangle),
    Dim(std::time::Instant),
    FindPlugins,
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
    /// The picture chosen, once it was seen to read, or why it doesn't.
    AppIconPicked(Option<Result<std::path::PathBuf, String>>),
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
    /// Advanced's Connection, copied as it reads.
    CopyConnection(String),
    WipeDms(backcord_core::application::WipeInput),
    /// Delete my messages in servers, in Bulk Actions: the word typed to
    /// confirm it, and what's done in its form.
    ServersWord(String),
    ServersFind(String),
    WipeServers(backcord_core::application::ServerWipeInput),
    /// The word typed to confirm a mass action of the risky plug-ins.
    MassWord(String),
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
    /// As [`Event::CopyText`], a secret.
    CopySecret(String, &'static str),
    /// Video Download's end: the file's name, or why not.
    VideoDownloaded(Result<String, String>),
    FriendsSaved(Option<std::path::PathBuf>),
    /// The friends' file written, or why not, in words.
    FriendsWritten(String),
    ImportFriends,
    /// Bulk Actions' data package: picked, then read.
    PickPackage,
    /// The data package's DM channels, read off the window's thread, or
    /// why it couldn't be; none when no file was picked.
    PackageRead(Option<Result<Vec<backcord_core::data_package::PackageDm>, String>>),
    FriendsPicked(Option<Vec<String>>),
    SoundPadStop,
    SoundPicked(usize, Option<Result<crate::layout::ChosenSound, String>>),
    /// My Account's and the Discord page's buttons.
    Account(pages::AccountEvent),
    /// My Account's security, Devices, and their dialogs.
    Security(pages::SecurityEvent),
    Game(pages::GameEvent),
    Clips(pages::ClipsEvent),
    Overlay(pages::OverlayEvent),
    /// Content & Social's and Activity Privacy's choices.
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
    /// Something on Family Center.
    Family(pages::FamilyEvent),
    /// Something done on Server Boost or Gift Inventory.
    Inventory(InventoryInput),
    /// Something done on Nitro, Subscriptions or Billing.
    Billing(BillingInput),
    /// Server Boost's search for a server, as typed.
    BoostSearch(String),
    /// Plugins' search typed; a card's info button, by the plugin's name.
    PluginSearch(String),
    /// Plugins' filter chosen: all, those on or those off.
    PluginFilter(PluginFilter),
    PluginInfo(String),
    /// Custom plug-ins: Load Plugin's file, and what came of it; the
    /// folder; looking again; a plug-in on or off, reloaded or removed;
    /// the console cleared.
    PickPlugin,
    /// Load Plugin's file, to install.
    PluginChosen(std::path::PathBuf),
    PluginPicked(Result<String, String>),
    PluginFolder,
    PluginsRescan,
    PluginEnable(String, bool),
    PluginReload(String),
    /// A custom plug-in's Remove, which asks first; none takes it back.
    PluginLeaving(Option<String>),
    PluginRemove(String),
    PluginRemoved(Result<(), String>),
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
        let mut body =
            crate::markdown::parse_among(written, &[], &used, link, "auto-status", |_| true);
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
        self.lit = None;
        self.marked = None;
        self.notice_test = None;
        if before != Some(section) {
            let desktop = crate::desktop::desktop();
            if desktop.reader_listens() {
                desktop.tell_reader(section.title(), true);
            }
        }
        if let Some(before) = before.filter(|before| *before != section) {
            leave_new(cx, before);
        }
        if before == Some(Section::Appearance) && section != Section::Appearance {
            self.leave_blend(cx);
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
        if before != Some(section) {
            self.signing_out = false;
            self.close_extra(cx);
        }
        if before.is_some_and(|before| before != section && changes_account(before)) {
            cx.dispatch(Action::Security(SecurityInput::Edit(None)));
        }
        if before.is_some_and(|before| before != section && BILLING_PAGES.contains(&before)) {
            cx.dispatch(Action::Billing(BillingInput::Leave));
        }
        if before == Some(Section::Devices) && section != Section::Devices {
            cx.dispatch(Action::Security(SecurityInput::AskLogOut(None)));
        }
        if before == Some(Section::FamilyCenter) && section != Section::FamilyCenter {
            pages::family_center::leave(self, cx);
        }
        let discord = discord_linked(cx.state()) || cx.state().preview;
        if discord && before != Some(section) {
            match section {
                Section::FamilyCenter => pages::family_center::enter(cx),
                Section::Account => {
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::PasswordSecurity => {
                    cx.dispatch(Action::Security(SecurityInput::LoadAccount));
                }
                Section::Devices => {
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
                Section::DataPrivacy => {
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
                Section::Nitro | Section::Subscriptions => {
                    cx.dispatch(Action::Billing(BillingInput::Load));
                }
                Section::Billing => {
                    cx.dispatch(Action::Billing(BillingInput::Load));
                    cx.dispatch(Action::Billing(BillingInput::LoadPayments));
                }
                _ => {}
            }
        }
        let clips = if section == Section::Clips {
            self.clip_asking = None;
            self.list_clips(cx, None)
        } else {
            Task::none()
        };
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
            clips,
            iced::widget::operation::snap_to(
                iced::widget::Id::new(PAGE),
                iced::widget::scrollable::RelativeOffset::START,
            ),
        ])
    }

    /// The setting `label` of the page `section`, which the search found:
    /// the page shown and scrolled to it. One among Voice's advanced
    /// settings turns them on, and Themes unfolds its More options, or the
    /// page wouldn't have it.
    fn go_to(&mut self, section: Section, label: String, cx: &mut Cx<'_>) -> Task<Message> {
        let advanced = self.look_among(cx.state()).is_advanced(section, &label);
        if advanced && !cx.layout.prefs.voice_advanced() {
            cx.layout.prefs.voice_advanced = Some(true);
            cx.keep("voice_advanced", true);
        }
        let shown = self.show(section, cx);
        if section == Section::Appearance {
            self.more =
                appearance::MORE_COLOURS | appearance::MORE_BACKGROUND | appearance::MORE_ISLAND;
        }
        shown.chain(search::reveal(PAGE, label, false))
    }

    /// The plug-in `card`, which the search found: the page it's at home
    /// on, or Plugins, with its section open, scrolled to it.
    fn go_to_card(&mut self, card: search::Card, cx: &mut Cx<'_>) -> Task<Message> {
        let home = card.home.filter(|home| listed(*home, cx.state()));
        if home.is_none() {
            self.plugin_filter = PluginFilter::All;
            // One whose own page isn't listed here shows only when it's
            // searched for.
            self.plugin_search = if card.home.is_some() {
                card.name.clone()
            } else {
                String::new()
            };
            let folded = &mut cx.layout.prefs.folded_plugin_groups;
            if let Some(at) = folded.iter().position(|key| key == card.group) {
                folded.remove(at);
                let folded = folded.clone();
                cx.keep("folded_plugin_groups", folded);
            }
        }
        let shown = self.show(home.unwrap_or(Section::Extras), cx);
        self.marked = Some(card.name.clone());
        shown.chain(search::reveal(PAGE, card.name, true))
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
            Event::Search(query) => self.search_for(query, cx.state()),
            // The root lays the page out (`App::gather_search`).
            Event::Gather => {}
            Event::Find(section, label) => return self.go_to(section, label, cx),
            Event::FindCard(card) => return self.go_to_card(card, cx),
            Event::FindFirst => {
                let query = fold(&self.query);
                if query.is_empty() {
                    return Task::none();
                }
                let state = cx.state();
                // A page's own name opens it; else the best match.
                let named = GROUPS
                    .iter()
                    .flat_map(|(_, sections)| sections.iter().copied())
                    .find(|&section| listed(section, state) && section.named(&query))
                    .map(search::Thing::Page);
                let goal = named.or_else(|| self.found.best(|section| listed(section, state)));
                match goal {
                    Some(search::Thing::Page(section)) => return self.show(section, cx),
                    Some(search::Thing::Row(row)) => {
                        return self.go_to(row.section, row.label, cx);
                    }
                    Some(search::Thing::Card(card)) => return self.go_to_card(card, cx),
                    None => {}
                }
            }
            Event::Landed(spot) => {
                let now = std::time::Instant::now();
                self.lit = Some((spot, now));
                return crate::after(LIT, Message::Settings(Event::Dim(now)));
            }
            Event::Dim(since) => {
                if self.lit.is_some_and(|(_, lit)| lit == since) {
                    self.lit = None;
                    self.marked = None;
                }
            }
            Event::FindPlugins => {
                self.plugin_search = self.query.trim().to_owned();
                self.plugin_filter = PluginFilter::All;
                return self.show(Section::Extras, cx);
            }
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
                // A word typed in one dialog confirms nothing in the next.
                self.mass_word.clear();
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
            Event::Family(event) => return pages::family_center::update(self, event, cx),
            Event::Linked(input) => {
                // An app deauthorized asks again before it's authorized.
                // Discord's list knows it by name, not by application.
                let gone = match cx.client.state().linked.asking.as_ref() {
                    Some(backcord_core::application::Unlink::App { name, .. })
                        if matches!(input, LinkedInput::Confirm) =>
                    {
                        Some(name.trim().to_owned())
                    }
                    _ => None,
                };
                if let Some(gone) = gone {
                    let grants = &mut cx.layout.prefs.activity_grants;
                    let before = grants.len();
                    grants.retain(|_, grant| grant.name.trim() != gone);
                    if grants.len() != before {
                        cx.keep("activity_grants", &cx.layout.prefs.activity_grants);
                    }
                }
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
            Event::Billing(input) => cx.dispatch(Action::Billing(input)),
            Event::Backy(event) => return crate::backy::update(&mut self.backy, event, cx),
            Event::Hardening(event) => {
                return crate::hardening::update(&mut self.hardening, event, cx);
            }
            Event::PluginSearch(query) => self.plugin_search = query,
            Event::PluginFilter(filter) => self.plugin_filter = filter,
            Event::PluginLeaving(id) => self.plugin_leaving = id,
            Event::PickPlugin => {
                return Task::perform(
                    async move {
                        let file = crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Load Plugin"))
                            .add_filter("plugin.toml, ZIP", &["toml", "zip"])
                            .pick_file()
                            .await?;
                        Some(file.path().to_owned())
                    },
                    |path| match path {
                        Some(path) => Message::Settings(Event::PluginChosen(path)),
                        None => Message::Nothing,
                    },
                );
            }
            Event::PluginChosen(path) => {
                self.plugin_note = None;
                self.plugin_busy = Some(PluginWork::Installing);
                return install_plugin(path);
            }
            Event::PluginPicked(done) => {
                self.plugin_busy = None;
                self.plugin_note = Some(done);
            }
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
                if self.plugin_busy.is_some() {
                    return Task::none();
                }
                self.plugin_note = None;
                self.plugin_leaving = None;
                self.plugin_busy = Some(PluginWork::Removing(id.clone()));
                // It waits for the plug-in to stop, then deletes its folder.
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || backcord_core::plugins::remove(&id))
                            .await
                            .unwrap_or_else(|error| Err(error.to_string()))
                    },
                    |done| Message::Settings(Event::PluginRemoved(done)),
                );
            }
            Event::PluginRemoved(done) => {
                self.plugin_busy = None;
                self.plugin_note = done.err().map(Err);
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
                        let file = crate::file_dialog::new()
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
                        let file = crate::file_dialog::new()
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
                    return pages::localedit::pick_file(*field, &cx.layout.prefs);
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
                        let file = crate::file_dialog::new()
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
                        crate::file_dialog::new()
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
                        let file = crate::file_dialog::new()
                            .set_title(backcord_iced_kit::i18n::tr("Choose a Picture"))
                            .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
                            .pick_file()
                            .await?;
                        let path = file.path().to_owned();
                        Some(
                            tokio::task::spawn_blocking(move || {
                                crate::custom_icon::read(&path).map(|_| path)
                            })
                            .await
                            .unwrap_or_else(|error| Err(error.to_string())),
                        )
                    },
                    |picked| Message::Settings(Event::AppIconPicked(picked)),
                );
            }
            Event::AppIconPicked(None) => {}
            Event::AppIconPicked(Some(Ok(path))) => self.pref(
                pages::Pref::CustomIcon(Some(path.to_string_lossy().into_owned())),
                cx,
            ),
            Event::AppIconPicked(Some(Err(why))) => {
                cx.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
            }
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
                        crate::file_dialog::new()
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
                    // Muted, it says why nothing played.
                    if let Some(why) = backcord_core::sounds::soundpad(path.into(), 1.0, 0.5, None)
                    {
                        cx.dispatch(backcord_core::application::Action::Notice(why.to_owned()));
                    }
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
            Event::CopySecret(text, notice) => {
                cx.dispatch(backcord_core::application::Action::Notice(
                    notice.to_owned(),
                ));
                return crate::copy_secret(text);
            }
            Event::PickVirtualCamera => {
                return Task::perform(
                    async {
                        crate::file_dialog::new()
                            .add_filter(
                                backcord_iced_kit::i18n::tr("Picture or GIF"),
                                &["png", "jpg", "jpeg", "gif", "webp"],
                            )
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
                pages::apply_virtual_camera(cx);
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
                        let mut asked = crate::file_dialog::new().set_file_name(name);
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
                let count = cx.state().friends.len();
                let written = async move {
                    let shown = path.display().to_string();
                    let written = tokio::task::spawn_blocking(move || std::fs::write(path, csv));
                    match written.await.unwrap_or_else(|error| Err(error.into())) {
                        Ok(()) => format!("Saved {count} friends to {shown}"),
                        Err(error) => format!("Couldn't save the file: {error}"),
                    }
                };
                return Task::perform(written, |note| {
                    Message::Settings(Event::FriendsWritten(note))
                });
            }
            Event::FriendsWritten(note) => self.mass_note = Some(note),
            Event::PickPackage => {
                return Task::perform(
                    async {
                        let path = crate::file_dialog::new()
                            .add_filter(
                                backcord_iced_kit::i18n::tr("Discord data package"),
                                &["zip"],
                            )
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
                        let path = crate::file_dialog::new()
                            .add_filter(backcord_iced_kit::i18n::tr("CSV or text"), &["csv", "txt"])
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())?;
                        tokio::task::spawn_blocking(move || {
                            // Without its zeros, the digits of a UTF-16
                            // file, as Excel writes, read as any other's.
                            let mut bytes = std::fs::read(path).unwrap_or_default();
                            bytes.retain(|byte| *byte != 0);
                            backcord_core::application::user_ids_in(&String::from_utf8_lossy(
                                &bytes,
                            ))
                        })
                        .await
                        .ok()
                    },
                    |users| Message::Settings(Event::FriendsPicked(users)),
                );
            }
            Event::FriendsPicked(Some(users)) => {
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
            Event::CopyConnection(words) => return iced::clipboard::write(words),
            Event::MassWord(word) => self.mass_word = word,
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
            Event::ServersWord(word) => self.servers_word = word,
            Event::ServersFind(name) => self.servers_find = name,
            Event::WipeServers(input) => {
                use backcord_core::application::{Action, ServerWipeInput};
                // Only Stop goes while Bulk Actions is off.
                if input != ServerWipeInput::Stop && !cx.layout.prefs.bulk_actions.unwrap_or(false)
                {
                    return Task::none();
                }
                if input == ServerWipeInput::Start && !pages::wipe_confirmed(&self.servers_word) {
                    return Task::none();
                }
                // Typed for what was counted, not for what comes next.
                self.servers_word.clear();
                cx.dispatch(Action::WipeServers(input));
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
            Event::Voice(event) => {
                let asks = matches!(event, voice::Event::AttenuationApps);
                self.voice_event(event, cx);
                if asks && self.voice.attenuated.is_some() {
                    return Task::perform(
                        async {
                            tokio::task::spawn_blocking(backcord_core::stream_audio::playing_apps)
                                .await
                                .unwrap_or_default()
                        },
                        |apps| {
                            Message::Settings(Event::Voice(voice::Event::AttenuationAppsFound(
                                apps,
                            )))
                        },
                    );
                }
            }
            Event::Theme(event) => return self.theme_event(event, cx),
            Event::Backup(event) => return self.backup_event(event, cx),
            Event::Record(target, on) => self.record(target, on),
            Event::Heard(heard) => self.heard(heard, cx),
            Event::Keybind(event) => self.keybind_event(event, cx),
        }
        Task::none()
    }

    /// A feature's dialog closes as its X closes it, so the core lets go of
    /// what it held: Bulk Actions' lists, and its search still going.
    fn close_extra(&mut self, cx: &mut Cx<'_>) {
        if self.extra.is_some() {
            drop(self.update(Event::Extra(None), cx));
        }
    }

    /// Escape closes an open dropdown, a dialog over the page (one Discord
    /// is answering stays), stops recording a key, then closes Settings.
    pub fn escape(&mut self, cx: &mut Cx<'_>) {
        if self.blend.is_some() {
            self.leave_blend(cx);
            return;
        }
        if self.open.take().is_some() {
            return;
        }
        if std::mem::take(&mut self.signing_out) {
            return;
        }
        if self.extra.is_some() {
            self.close_extra(cx);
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
        let family = &cx.state().family;
        if family.asking.is_some() {
            if !family.busy {
                cx.dispatch(Action::Family(FamilyInput::Ask(None)));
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
        let billing = &cx.state().billing;
        if BILLING_PAGES.contains(&self.section())
            && (billing.order.is_some() || billing.asking.is_some())
        {
            // The core keeps it open while an answer is waited for.
            cx.dispatch(Action::Billing(BillingInput::Close));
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
        self.signing_out = false;
        // Bulk Actions' search stops with its dialog, which still shows
        // while Settings are drawn going.
        if cx.state().mass_actions.is_some() {
            cx.dispatch(Action::MassActions(
                backcord_core::application::MassInput::Close,
            ));
        }
        // The mic test's call hears again, muted as it was.
        self.end_mic_test(cx);
        if let Some(section) = self.section {
            leave_new(cx, section);
        }
        self.leave_blend(cx);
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
        // What was read of payments isn't kept.
        cx.dispatch(Action::Billing(BillingInput::Forget));
        pages::family_center::leave(self, cx);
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

/// Whether `section` has the dialogs that change the account.
fn changes_account(section: Section) -> bool {
    ACCOUNT_PAGES.contains(&section) || section == Section::Devices
}

/// Whether the column lists `section` here: Discord's own sections outside
/// the preview, and the account's others for one linked to Discord.
fn listed(section: Section, state: &AppState) -> bool {
    match section {
        Section::Discord | Section::Games | Section::Privacy | Section::ActivityPrivacy => {
            !state.preview
        }
        Section::PasswordSecurity
        | Section::AccountStatus
        | Section::Devices
        | Section::FamilyCenter
        | Section::DataPrivacy
        | Section::Nitro
        | Section::Subscriptions
        | Section::Billing => state.preview || discord_linked(state),
        _ => true,
    }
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

    /// The light over the setting the search went to: a band that fades, or
    /// an outline that stays as it is with Reduced motion.
    fn lit(self) -> Element<'a, Message> {
        const AROUND: f32 = 8.0;
        let Some((spot, since)) = self.s.lit.filter(|_| self.s.marked.is_none()) else {
            return Space::new().into();
        };
        container(self.glow(since).height(spot.height + 2.0 * AROUND))
            .padding(iced::Padding::ZERO.top((spot.y - form::PAGE_TOP - AROUND).max(0.0)))
            .into()
    }

    /// The light over the card of the plug-in `name`, while it's the one
    /// the search went to.
    fn card_light(self, name: &str) -> Option<Element<'a, Message>> {
        let (_, since) = self.s.lit?;
        (self.s.marked.as_deref() == Some(name))
            .then(|| self.glow(since).height(Length::Fill).into())
    }

    /// A light on since `since`, going out over [`LIT`].
    fn glow(self, since: std::time::Instant) -> crate::widgets::Gauge<'a> {
        use iced::advanced::{Renderer as _, renderer::Quad};
        let accent = self.cx.look.theme.accent;
        let still = crate::access::still(&self.cx.layout.prefs);
        let every = if still {
            LIT
        } else {
            std::time::Duration::from_millis(33)
        };
        crate::widgets::gauge(every, move |renderer, bounds| {
            let gone = backcord_iced_kit::widgets::motion::draw_time()
                .saturating_duration_since(since)
                .as_secs_f32()
                / LIT.as_secs_f32();
            let (edge, ground) = if still {
                (1.0, 0.0)
            } else {
                let left = (1.0 - gone).clamp(0.0, 1.0);
                (left, 0.18 * left)
            };
            renderer.fill_quad(
                Quad {
                    bounds,
                    border: iced::border::rounded(8)
                        .width(2)
                        .color(Color { a: edge, ..accent }),
                    ..Default::default()
                },
                Color {
                    a: ground,
                    ..accent
                },
            );
        })
    }

    /// The page of `section`.
    fn page_of(self, section: Section) -> Element<'a, Message> {
        match section {
            Section::Account => self.account_page(),
            Section::PasswordSecurity => self.password_security_page(),
            Section::AccountStatus => self.account_status_page(),
            Section::Devices => self.devices_page(),
            Section::FamilyCenter => self.family_center_page(),
            Section::Nitro => self.nitro_page(),
            Section::Subscriptions => self.subscriptions_page(),
            Section::Billing => self.billing_page(),
            Section::StreamerMode => self.streamer_mode_page(),
            Section::DataPrivacy => self.data_privacy_page(),
            Section::Voice => self.voice_page(),
            Section::Messages => self.messages_page(),
            Section::Notifications => self.notifications_page(),
            Section::Accessibility => self.accessibility_page(),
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
        }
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
        let page = self.page_of(section);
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
        // Another page comes in its own way, under the header that stays.
        let page: Element<'a, Message> =
            crate::widgets::motion::enter(page, crate::widgets::motion::key(section.title()));
        // Always a stack, so lighting a setting keeps the page's state.
        let page = iced::widget::stack![page, self.lit()];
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
        .height(Length::Fill);
        // Settings Theme's gradient behind the card, its grounds over it.
        let themed = crate::look_extras::settings_ground(self.cx);
        let panel = crate::look_extras::over_ground(theme.panel, themed.is_some());
        let radius = crate::sheet::RADIUS;
        let content = container(column![header, body])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| {
                crate::style::rounded(panel, crate::style::corners([0.0, radius, radius, 0.0]))
            });
        let chat = crate::look_extras::over_ground(theme.chat, themed.is_some());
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
            Some(extra) => dialog::inner(self.extra_dialog(extra), "settings-extra"),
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
        // The question before signing out, which the column asks on any page,
        // or an account's dialog.
        let over = if settings.signing_out {
            self.sign_out_dialog()
        } else if changes_account(section) {
            self.account_dialog().or_else(|| self.log_out_dialog())
        } else if LINKED_PAGES.contains(&section) {
            self.unlink_dialog()
        } else if section == Section::FamilyCenter {
            self.family_dialog()
        } else if section == Section::ServerBoost {
            self.boost_dialog()
        } else if BILLING_PAGES.contains(&section) {
            self.billing_dialog()
        } else if section == Section::Stalking {
            // Stalking's warning, the first time it's turned on.
            crate::backy::stalking_dialog(&settings.backy.stalking, self.cx)
        } else {
            None
        };
        let over: Element<'a, Message> = match over {
            Some(dialog) => dialog::inner(dialog, "settings-dialog"),
            None => iced::widget::Space::new().into(),
        };
        let card: Element<'a, Message> = iced::widget::stack![card, over].into();
        self.beside_blend(crate::sheet::backdrop(
            theme,
            card,
            margin(self.cx.look.window),
            Message::Settings(Event::Close),
        ))
    }

    /// The account's name in its display name style, where it has one that
    /// fits in `room`; else plain, cut short with an ellipsis.
    fn account_name(self, size: f32, room: f32) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = self.cx.account.name.as_str();
        let style = self
            .cx
            .state
            .cosmetics
            .style(self.cx.state.account_style.as_ref());
        if let Some(style) = style
            && !form::is_listing()
            && let Some(look) = crate::looks::name_look(Some(style), name, false, theme.dark)
        {
            let version = iced::advanced::graphics::text::font_system()
                .read()
                .expect("font system")
                .version();
            let key = (*style, size as u32, version, theme.dark);
            let mut drawn = self.s.names.borrow_mut();
            let known = drawn
                .iter()
                .position(|made| made.name == name && made.key == key);
            let at = known.unwrap_or_else(|| {
                // One a size: the head's and Account Info's.
                drawn.retain(|made| made.key.1 != key.1);
                drawn.push(OwnName {
                    name: name.to_owned(),
                    key,
                    picture: crate::paint::NamePicture::new(&look, name, size, 700),
                });
                drawn.len() - 1
            });
            let picture = &drawn[at].picture;
            if picture.width <= room {
                return picture.view();
            }
        }
        crate::elide::elide(name)
            .size(size)
            .font(BOLD)
            .color(theme.text)
            .into()
    }

    /// The sections' column: the account with Edit Profile, the search,
    /// the sections under their groups (only those that match a search),
    /// and which build this is.
    fn nav(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let account = self.cx.account;
        let linked = self.linked();
        let mut names = column![self.account_name(16.0, HEAD_NAME)].spacing(4);
        if linked {
            let (muted, ink) = (theme.muted, theme.text);
            names = names.push(crate::widgets::press::key_button(
                backcord_iced_kit::i18n::tr("Edit Profile"),
                theme.text,
                4.0,
                Some(Message::Settings(Event::EditProfile)),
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
            ));
        }
        // The avatar moves and wears its decoration, which reaches past it by
        // a tenth on each side: nothing around it clips, nor the name, whose
        // style's halo does too.
        let state = self.cx.state;
        let head = row![
            self.cx.face(
                crate::pictures::Face::new(account.avatar.as_deref(), &account.name, HEAD_FACE)
                    .decoration(
                        state
                            .cosmetics
                            .decoration(state.account_decoration.as_deref()),
                        true,
                    )
            ),
            container(names).width(Length::Fill)
        ]
        .spacing(HEAD_GAP)
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            left: HEAD_LEFT,
            right: HEAD_RIGHT,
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
            .on_input(|query| Message::Settings(Event::Search(query)))
            .on_submit(Message::Settings(Event::FindFirst)),
        )
        .padding([0, 16]);
        // As the page's own search reads it: spaces around it count for none.
        let query = fold(&settings.query);
        let entries = if query.is_empty() {
            self.all_rows()
        } else {
            self.result_rows(&query)
        };
        let list = scroll_view(container(entries).padding(iced::Padding {
            left: 16.0,
            right: 16.0,
            bottom: 16.0,
            ..iced::Padding::ZERO
        }))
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

    /// Discord's last rows: What's New, which opens Updates with this
    /// version and a newer one's notes, and Log Out, which asks first (Back
    /// to sign in in the preview, which has nothing to sign out of).
    fn foot_rows(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let tr = backcord_iced_kit::i18n::tr;
        let row = |icon, label: &'static str, danger, message| {
            crate::sheet::nav_row(
                look,
                icon,
                label,
                crate::sheet::NavState {
                    selected: false,
                    danger,
                    fresh: false,
                },
                NAV_ROW,
                message,
            )
        };
        let out = if self.cx.state.preview {
            row(
                Icon::LogOut,
                tr("Back to sign in"),
                false,
                Message::Settings(Event::Account(pages::AccountEvent::SignOut(false))),
            )
        } else {
            row(
                Icon::LogOut,
                tr("Log Out"),
                true,
                Message::Settings(Event::Account(pages::AccountEvent::AskSignOut(true))),
            )
        };
        column![
            bar(look.theme.line, Length::Fill, 1),
            row(
                Icon::Announcement,
                tr("What's New"),
                false,
                Message::Settings(Event::Open(Section::About)),
            ),
            out
        ]
        .spacing(8)
        .padding(iced::Padding::ZERO.top(16.0))
        .into()
    }

    /// The column's groups and their sections, with no search: a group folds
    /// under its name with a click.
    fn all_rows(self) -> iced::widget::Column<'a, Message> {
        let theme = self.cx.look.theme;
        let folded_groups = &self.cx.layout.prefs.folded_settings;
        let mut entries = column![];
        for (index, (group, sections)) in GROUPS.iter().enumerate() {
            let key = nav_key(group);
            let at = crate::app::key(&key);
            let folded = folded_groups.contains(&key);
            let name = crate::widgets::press::key_button(
                backcord_iced_kit::i18n::tr(group),
                theme.text,
                4.0,
                Some(Message::Settings(Event::Fold(key.clone()))),
                button(
                    row![
                        self.cx.look.chevron(!folded, 12, theme.muted),
                        crate::elide::elide(backcord_iced_kit::i18n::tr(group))
                            .size(12)
                            .color(theme.muted),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .height(Length::Fill),
                )
                .padding([0, 4])
                .width(Length::Fill)
                .height(24)
                .on_press(Message::Settings(Event::Fold(key)))
                .style(controls::lit_style(None, theme.wash(0.06), 4.0)),
            );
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
            let mut rows = column![];
            if index == 0 {
                rows = rows.push(self.account_rows(""));
            }
            for &section in *sections {
                // Account's own are under its row.
                if ACCOUNT_PAGES.contains(&section) || !listed(section, self.cx.state) {
                    continue;
                }
                rows = rows.push(self.nav_row(section, self.s.section() == section));
            }
            // They go in and out of sight under the name.
            entries = entries.push(crate::widgets::unroll::fold(rows, !folded, at));
        }
        entries.push(self.foot_rows())
    }

    /// What the search for `query`, folded, found, best first: each page
    /// that matches or has a setting that does, those under it, Account's
    /// pages under its own row, and the plug-ins under Plugins, each with
    /// the page it's on. At the end, the same words among the plugins.
    fn result_rows(self, query: &str) -> iced::widget::Column<'a, Message> {
        let theme = self.cx.look.theme;
        let found = &self.s.found;
        // Account's row, which is none of the pages, when one of them is.
        let account = self
            .account_found(query)
            .into_iter()
            .map(|page| found.score(page).max(1))
            .max();
        let mut results: Vec<(u32, Option<Section>)> =
            account.map(|score| (score, None)).into_iter().collect();
        results.extend(
            GROUPS
                .iter()
                .flat_map(|(_, sections)| sections.iter().copied())
                .filter(|section| {
                    !ACCOUNT_PAGES.contains(section) && listed(*section, self.cx.state)
                })
                .map(|section| (found.score(section), Some(section)))
                .filter(|(score, _)| *score > 0),
        );
        // Those as good stay in the column's order.
        results.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let mut entries = column![];
        if results.is_empty() {
            entries = entries.push(
                container(
                    text(backcord_iced_kit::i18n::tr("No results"))
                        .size(14)
                        .color(theme.muted),
                )
                .padding([8, 8]),
            );
        }
        for (_, section) in results {
            let Some(section) = section else {
                entries = entries.push(self.account_rows(query));
                continue;
            };
            entries = entries.push(self.nav_row(section, self.s.section() == section));
            let mut leaves = self.found_rows(section);
            if section == Section::Extras {
                leaves.extend(self.found_cards());
            }
            if !leaves.is_empty() {
                entries = entries.push(crate::sheet::nav_leaves(theme, leaves));
            }
        }
        entries.push(crate::sheet::nav_leaf(
            self.cx.look,
            backcord_iced_kit::i18n::tr("Search the plugins too"),
            false,
            NAV_LEAF,
            Message::Settings(Event::FindPlugins),
        ))
    }

    /// Account's pages a search for `query` shows, all of them without one.
    fn account_found(self, query: &str) -> Vec<Section> {
        let discord = self.linked() || self.cx.state.preview;
        let account = backcord_iced_kit::i18n::tr("Account");
        let named = !query.is_empty() && fold(account).contains(query);
        ACCOUNT_PAGES
            .into_iter()
            .filter(|page| discord || *page == Section::Account)
            .filter(|page| query.is_empty() || named || self.s.found.score(*page) > 0)
            .collect()
    }

    /// The best settings the search found on `section`, each going to it.
    fn found_rows(self, section: Section) -> Vec<Element<'a, Message>> {
        self.s
            .found
            .rows
            .iter()
            .filter(|(_, row)| row.section == section)
            .map(|(_, row)| {
                crate::sheet::nav_leaf(
                    self.cx.look,
                    search::quiet(&row.label),
                    false,
                    NAV_LEAF,
                    Message::Settings(Event::Find(section, row.label.clone())),
                )
            })
            .collect()
    }

    /// The best plug-ins the search found, each going to its card, with
    /// the page that has it when that isn't Plugins.
    fn found_cards(self) -> Vec<Element<'a, Message>> {
        self.s
            .found
            .cards
            .iter()
            .map(|(_, card)| {
                let home = card.home.filter(|home| listed(*home, self.cx.state));
                let words = match home {
                    Some(home) => format!("{} · {}", card.name, home.title()),
                    None => card.name.clone(),
                };
                crate::sheet::nav_leaf(
                    self.cx.look,
                    words,
                    false,
                    NAV_LEAF,
                    Message::Settings(Event::FindCard(card.clone())),
                )
            })
            .collect()
    }

    /// Account's row, and under it while unfolded its pages, indented past
    /// a guide line: Account Info alone for an account not linked to
    /// Discord, which has no others. A search shows the pages that match,
    /// unfolded, and Account itself when its name does.
    fn account_rows(self, query: &str) -> Element<'a, Message> {
        let look = self.cx.look;
        let shown = self.s.section();
        let account = backcord_iced_kit::i18n::tr("Account");
        let pages = self.account_found(query);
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
        )];
        let leaves = pages
            .into_iter()
            .flat_map(|page| {
                let mut rows = vec![crate::sheet::nav_leaf(
                    look,
                    page.title(),
                    shown == page,
                    NAV_LEAF,
                    Message::Settings(Event::Open(page)),
                )];
                let found = self.found_rows(page);
                if !found.is_empty() {
                    rows.push(crate::sheet::nav_leaves(look.theme, found));
                }
                rows
            })
            .collect();
        let leaves = container(crate::sheet::nav_leaves(look.theme, leaves))
            .padding(iced::Padding::ZERO.top(2.0));
        let at = crate::app::key("account");
        rows = rows.push(crate::widgets::unroll::fold(leaves, open, at));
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
                crate::elide::elide(format!(" · {}", build.details))
                    .size(12)
                    .color(theme.muted),
            );
        }
        let face = crate::widgets::press::key_button(
            backcord_iced_kit::i18n::tr("Copy version"),
            theme.text,
            6.0,
            Some(Message::Settings(Event::CopyVersion)),
            button(
                column![
                    crate::elide::elide(build.headline.as_str())
                        .size(12)
                        .color(theme.muted),
                    second
                ]
                .spacing(4),
            )
            .padding([4, 8])
            .width(Length::Fill)
            .on_press(Message::Settings(Event::CopyVersion))
            .style(|_, _| button::Style::default()),
        );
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
        0 => crate::style::good(theme),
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

impl Event {
    /// Whether it's what a file dialog or a download brought, which is kept
    /// though Settings closed meanwhile, or were never open.
    pub fn outlives(&self) -> bool {
        match self {
            Self::VideoDownloaded(_) | Self::FriendsWritten(_) => true,
            Self::GifsExported(done) => done.is_some(),
            Self::GifsImported(done) => done.is_some(),
            Self::SoundPicked(_, picked) => picked.is_some(),
            Self::AppIconPicked(picked) => picked.is_some(),
            Self::StreamPreviewPicked(path)
            | Self::VirtualCameraPicked(path)
            | Self::FriendsSaved(path) => path.is_some(),
            Self::SoundPadPicked(paths) => !paths.is_empty(),
            Self::Theme(ThemeEvent::Imported(text)) => text.is_some(),
            Self::Theme(ThemeEvent::Exported(note)) => note.is_some(),
            Self::Backup(backup::Event::Exported(note)) => note.is_some(),
            Self::Pref(pages::Pref::LocalEdit(pages::localedit::Setting::Picked(.., path))) => {
                path.is_some()
            }
            Self::Clips(pages::ClipsEvent::Located(folder)) => folder.is_some(),
            // Why a clip couldn't be deleted.
            Self::Clips(pages::ClipsEvent::Listed(.., undeleted)) => undeleted.is_some(),
            _ => false,
        }
    }
}

impl Settings {
    /// What a page would say of what was just done, for a notice where no
    /// page is open.
    pub fn note(&mut self) -> Option<String> {
        self.theme_note
            .take()
            .or_else(|| self.backup.note.take())
            .or_else(|| self.mass_note.take())
            .or_else(|| self.sound_note.take())
            .or_else(|| self.clip_note.take())
    }

    /// The feature whose settings' dialog is open, if any.
    pub fn extra_open(&self) -> Option<pages::Extra> {
        self.extra
    }
}

impl Settings {
    /// The plugin whose settings' dialog is open (`system_tools.rs`'s clock).
    pub fn system_tools_extra(&self) -> Option<pages::Extra> {
        self.extra
    }
}
