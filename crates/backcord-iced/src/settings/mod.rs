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
mod events;
pub(crate) mod from_picture;
pub mod keybinds;
mod pages;
mod search;
pub use search::{Finder, TOGETHER as SEARCH_TOGETHER, quiet as quiet_label};
#[cfg(test)]
pub use search::{index, laid_out, lands_on, met};
pub(crate) mod shape_presets;
pub(crate) mod share_theme;
pub(crate) mod theme_gallery;
mod theme_parts;
mod theme_preview;
mod theme_reads;
pub(crate) use pages::copy_sound;
pub mod updates;
mod view;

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
#[cfg(test)]
pub use pages::discord_changes;
#[cfg(test)]
pub use pages::help_places;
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
#[cfg(test)]
pub use pages::storage;
pub use pages::timed_messages;
pub use pages::tool_plugins::{self, Job as ToolJob, run_job as run_tool_job};
#[cfg(test)]
pub use pages::trust;
#[cfg(test)]
pub use pages::usage;
pub(crate) use pages::{People, listed_person, mark_person, notify_menus, notify_rules, quiet_now};
pub(crate) use pages::{Tweak, auto_theme, auto_theme_due, clean_name, within_minutes};
pub use pages::{
    app_pictures, auto_bump, auto_delete, auto_voice_status, blocked_pictures, custom_activity,
    emulate_platform, fake_nitro, language, network, relationship_notifier, show_language,
};
pub use pages::{
    apply_compose_plus, apply_composing, apply_profile_plugins, apply_quick_tools, scheduled_list,
};
pub use pages::{apply_server_plugins, server_plugins};
pub use pages::{ignored_activities, music_presence};
#[cfg(test)]
pub use pages::{sound_maker, sound_pack};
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

/// Whether the mic test runs on Voice & video, or the recording to compare
/// the noise suppressors on changes by itself.
pub fn mic_testing(settings: &Settings) -> bool {
    settings.section() == Section::Voice
        && (settings.voice.testing
            || settings
                .voice
                .trial
                .as_ref()
                .is_some_and(backcord_core::noise_trial::Trial::busy))
}

/// Whether a sound is being recorded for a preset.
pub fn sound_recording(settings: &Settings) -> bool {
    settings
        .sound_maker
        .as_ref()
        .is_some_and(pages::sound_maker::Maker::recording)
}

/// A beat while one is, for its shape and its end.
pub fn sound_beat() -> Message {
    pages::sound_maker::beat()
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
    /// Services & Privacy: who BACKCORD talks to, what custom
    /// plug-ins may use, and the problem report (`pages/trust.rs`).
    Services,
    /// What Discord changed, as BACKCORD noticed
    /// (`pages/discord_changes.rs`).
    DiscordChanges,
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
    /// Help: what does what's asked, where it is, and what one coming from
    /// Discord finds changed (`pages/help.rs`).
    Help,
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
            Section::Services => "outside-services",
            Section::DiscordChanges => "discord-changes",
            Section::Games => "games",
            Section::Privacy => "privacy",
            Section::ActivityPrivacy => "activity-privacy",
            Section::Clips => "clips",
            Section::Overlay => "overlay",
            Section::Keybinds => "keybinds",
            Section::Language => "language",
            Section::About => "updates",
            Section::Help => "help",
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
            Section::Services => backcord_iced_kit::i18n::tr("Services & Privacy"),
            Section::DiscordChanges => backcord_iced_kit::i18n::tr("What Discord changed"),
            Section::Games => backcord_iced_kit::i18n::tr("Registered Games"),
            Section::Privacy => backcord_iced_kit::i18n::tr("Content & Social"),
            Section::ActivityPrivacy => backcord_iced_kit::i18n::tr("Activity Privacy"),
            Section::Clips => backcord_iced_kit::i18n::tr("Clips"),
            Section::Overlay => backcord_iced_kit::i18n::tr("Game Overlay"),
            Section::Keybinds => backcord_iced_kit::i18n::tr("Keybinds"),
            Section::Language => backcord_iced_kit::i18n::tr("Language"),
            Section::About => backcord_iced_kit::i18n::tr("Updates"),
            Section::Help => backcord_iced_kit::i18n::tr("Help"),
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
            Section::Services => Icon::Globe,
            Section::DiscordChanges => Icon::Search,
            Section::Games => Icon::Play,
            Section::Privacy => Icon::Shield,
            Section::ActivityPrivacy => Icon::Gamepad,
            Section::Clips => Icon::Clips,
            Section::Overlay => Icon::Monitor,
            Section::Keybinds => Icon::Keyboard,
            Section::Language => Icon::Globe,
            Section::About => Icon::Refresh,
            Section::Help => Icon::Help,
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
            Section::Help => &["Find a function"],
            Section::Services => &["Copy report", "Plugin permissions"],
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

/// The column's groups and their sections, the user's own order: what's used
/// most first, what's alike together, and what costs money last. The first
/// group starts with Account and its pages.
const GROUPS: [(&str, &[Section]); 7] = [
    (
        "User Settings",
        &[
            Section::Account,
            Section::PasswordSecurity,
            Section::AccountStatus,
            Section::Devices,
            Section::Connections,
            Section::AuthorizedApps,
            Section::FamilyCenter,
        ],
    ),
    (
        "App Settings",
        &[
            Section::Appearance,
            Section::Messages,
            Section::Notifications,
            Section::Voice,
            Section::Keybinds,
            Section::Language,
            Section::Accessibility,
            Section::Performance,
            Section::Advanced,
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
    (
        "Privacy & Security",
        &[
            Section::Security,
            Section::DataPrivacy,
            Section::Privacy,
            Section::ActivityPrivacy,
            Section::StreamerMode,
            Section::Services,
        ],
    ),
    (
        "Games & Clips",
        &[Section::Games, Section::Overlay, Section::Clips],
    ),
    (
        "BACKCORD",
        &[
            Section::DiscordChanges,
            Section::Discord,
            Section::About,
            Section::Help,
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
];

/// Which dropdown is open, at most one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Microphone,
    Speaker,
    /// The soundboard's own speakers.
    SoundboardSpeaker,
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
    /// The theme of one of Auto Theme Switcher's seasons, by its place.
    Season(usize),
}

/// Settings while open.
#[derive(Default)]
pub struct Settings {
    pub section: Option<Section>,
    /// How Bulk Actions' last friends list export or import went.
    pub mass_note: Option<String>,
    /// How many times each text kept from the channel or the servers it's
    /// for until the typing rests was changed, by [`Typing`].
    pub typed: [u64; 5],
    /// The clip whose editor was asked for last.
    pub clip_asked: Option<std::path::PathBuf>,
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
    /// Help's question and what answers it.
    help: pages::Help,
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
    /// Updates' Go back one version: its question while it's asked.
    pub going_back: crate::updates::GoingBack,
    /// Its Try another BACKCORD: the program picked, and how it went.
    pub trying: crate::updates::Trying,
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
    /// What From a picture, Share or Themes in a folder opened under
    /// Themes' buttons.
    pub theme_ways: Option<appearance::Ways>,
    /// Themes in a folder: its themes, and the one being tried.
    pub gallery: theme_gallery::State,
    /// The last ask for a theme from a file or the clipboard, by its number
    /// (`Settings::new_ask`): what another brings comes too late.
    pub theme_ask: u64,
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
    /// The game of Per-game settings whose choices are open, by its place.
    pub game_rule: Option<usize>,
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
    /// The page whose "Reset this page" is being asked about.
    pub page_reset: Option<Section>,
    /// Advanced's Storage: what was counted, and what's asked about.
    pub storage: pages::storage::State,
    /// Advanced's Picture cache, as it's moved.
    pub picture_place: pages::picture_place::State,
    /// Performance's Memory and the times the window stopped answering.
    pub usage: pages::usage::State,
    /// What Keybinds' list of keyboard shortcuts is searched for.
    pub shortcut_search: String,
    /// Why the last file chosen for a sound wasn't taken.
    pub sound_note: Option<String>,
    /// The sound being made for one of BACKCORD's, under its row.
    pub sound_maker: Option<pages::sound_maker::Maker>,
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
    /// Custom Commands' list: the saved reply open to be written.
    saved_replies: pages::SavedReplies,
    /// Extra Features: the feature whose settings' dialog is open.
    extra: Option<pages::Extra>,
    /// What I Remember You kept, while its dialog is open; none while it's
    /// being read.
    remembered: Option<std::sync::Arc<backcord_core::backcord_discord::people_plus::Memory>>,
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
    /// Services & Privacy's problem report, shown before it's
    /// copied.
    pub report: pages::trust::Report,
    /// When What Discord changed was last opened before now, in
    /// milliseconds since 1970: what came after is marked new.
    pub changes_looked: u64,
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
            Self::Cache => pages::picture_place::folder(root),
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
    /// What's written in Help's field, and Enter there: its first answer.
    Ask(String),
    AskFirst,
    /// The plug-in of this name in English, on its card in Plugins.
    ToPlugin(&'static str),
    /// Services & Privacy's problem report.
    Trust(pages::trust::Event),
    /// What Discord changed's buttons.
    DiscordChanges(pages::discord_changes::Event),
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
    /// What I Remember You kept, read as its dialog opened.
    Remembered(std::sync::Arc<backcord_core::backcord_discord::people_plus::Memory>),
    FriendsPicked(Option<Vec<String>>),
    SoundPadStop,
    SoundPicked(
        usize,
        Option<(usize, String)>,
        Option<Result<crate::layout::ChosenSound, String>>,
    ),
    /// The typing of one of these texts rested, at its change so numbered.
    Typed(Typing, u64),
    /// One the sound maker saved, for the sound at a place, in the preset
    /// (its place and name) that played at the click.
    SoundMade(
        usize,
        Option<(usize, String)>,
        Result<crate::layout::ChosenSound, String>,
    ),
    /// A sound made on the grid or from the microphone.
    SoundMaker(pages::sound_maker::Event),
    /// A sound preset as one file, to share.
    SoundPack(pages::sound_pack::Event),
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
    /// "Reset this page" asked for on a page, or thought better of; and done.
    AskPageReset(Option<Section>),
    ResetPage(Section),
    /// Something done in Advanced's Storage.
    Storage(pages::storage::Event),
    /// Advanced's Picture cache, moved to another disk or back.
    PicturePlace(pages::picture_place::Event),
    /// Something done in Performance's Memory, or its hangs read.
    Usage(pages::usage::Event),
    /// Keybinds' search of the keyboard shortcuts, as typed.
    ShortcutSearch(String),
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

/// A text that goes out of BACKCORD as it's typed, which waits for the
/// typing to rest: a voice channel would get every letter, and a server
/// at an address half typed the key meant for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typing {
    /// Auto Voice Status's.
    VoiceStatus,
    /// The media servers' addresses and keys.
    Presence,
    /// Music Rich Presence's name and key.
    MusicPresence,
    /// Custom Activity's texts and pictures.
    CustomActivity,
    /// Mermaid Diagrams' server, which is sent the diagrams.
    MermaidServer,
}

impl Event {
    /// Whether it's what a file dialog or a download brought, which is kept
    /// though Settings closed meanwhile, or were never open.
    pub fn outlives(&self) -> bool {
        match self {
            Self::VideoDownloaded(_) | Self::FriendsWritten(_) | Self::SoundMade(..) => true,
            Self::GifsExported(done) => done.is_some(),
            Self::GifsImported(done) => done.is_some(),
            Self::SoundPicked(_, _, picked) => picked.is_some(),
            // What was typed goes where it's for all the same.
            Self::Typed(..) => true,
            Self::SoundPack(pages::sound_pack::Event::Exported(done)) => done.is_some(),
            Self::SoundPack(pages::sound_pack::Event::Imported(read)) => read.is_some(),
            Self::AppIconPicked(picked) => picked.is_some(),
            Self::StreamPreviewPicked(path)
            | Self::VirtualCameraPicked(path)
            | Self::FriendsSaved(path) => path.is_some(),
            Self::SoundPadPicked(paths) => !paths.is_empty(),
            Self::Theme(ThemeEvent::Imported(text)) => text.is_some(),
            Self::Theme(ThemeEvent::Read(file)) => file.is_some(),
            Self::Theme(ThemeEvent::Exported(note)) => note.is_some(),
            Self::Backup(backup::Event::Exported(note)) => note.is_some(),
            // The settings are the copy's already: BACKCORD must start again.
            Self::Backup(backup::Event::Restored(_)) => true,
            Self::Backup(backup::Event::Shared(backup::shared::Event::Picked(folder)))
            | Self::PicturePlace(pages::picture_place::Event::Picked(folder)) => folder.is_some(),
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
