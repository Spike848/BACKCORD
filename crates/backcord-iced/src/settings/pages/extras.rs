//! Plugins (extra features): a search over them, then a card for each, two
//! to a row, with its name, an info button that shows what it does, a gear
//! for those with settings and its switch. The gear opens the feature's settings in a dialog over
//! Settings, which Escape, Close or a click outside closes.

use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, opaque, row, stack, text},
};

use super::{Pref, TcSwitch, pref};
use crate::settings::{Event, Page, PluginFilter, PluginWork};
use crate::{
    app::Message,
    controls::{Kind, action, choices, choices_within},
    fonts::BOLD,
    form::{self, switch},
    icon_viewer::{DEFAULT_SIZE, FORMATS, SIZE_NAMES},
    pictures::Icon,
    stream_proof::{DEFAULT_LOCATION, LOCATIONS},
};

/// The features with settings of their own, whose dialog the gear opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    EmulatePlatforms,
    KeyboardSounds,
    MessageLogger,
    SilentTyping,
    ViewIcons,
    StreamProof,
    RelationshipNotifier,
    FakeNitro,
    BadgeSpoofer,
    LarpCord,
    AutoDelete,
    AutoBump,
    AutoVoiceStatus,
    CustomActivity,
    MusicPresence,
    StreamBitrate,
    StreamPreview,
    SoundPad,
    StatusCycler,
    AutoZip,
    FileHost,
    VoiceStats,
    TimedMessages,
    ShowMeYourName,
    StaffTags,
    /// The plug-ins for writing and messages (`composing.rs`).
    ClickActions,
    ReplyPings,
    SilentToggle,
    TextReplace,
    ScheduledMessages,
    CustomCommands,
    Signature,
    WordGuard,
    MessageBurst,
    /// Secret Guard, Undo Send and Confirm Mass Mentions
    /// (`sendguard_settings.rs`).
    SecretGuard,
    UndoSend,
    ConfirmMentions,
    /// A small plug-in's settings (`chat_extras_page.rs`).
    ChatExtras(super::chat_extras_page::Switch),
    /// Send Timestamps' key (`quick_tools.rs`).
    SendTimestamps,
    /// Pop Out Chat (`chatwin_page.rs`).
    ChatWin,
    /// Custom plug-ins' console.
    PluginConsole,
    Questify,
    BadgeFarmer,
    BulkActions,
    VoiceWatch,
    VirtualCamera,
    /// The notification plug-ins (`notify_plugins.rs`).
    OnePing,
    BypassDnd,
    QuietHours,
    KeywordNotify,
    MessageNotifier,
    SilenceUsers,
    AntiPing,
    HideServers,
    ServerPinner,
    UnreadCountBadge,
    BlockKeywords,
    CustomUserColors,
    Timezones,
    CollapsibleUi,
    ClientBlock,
    QuickReactions,
    ContentWarning,
    UrlHighlighter,
    AutoTranslate,
    WhitelistedEmojis,
    StickerBlocker,
    TriggerWarning,
    GifTransfer,
    SoloAudio,
    UniversalVolume,
    IgnoreCalls,
    /// Keep Awake in Calls (`sysplus_system.rs`).
    SysplusKeepAwake,
    /// A tweak's settings (`tweaks.rs`).
    Tweak(super::tweaks::Tweak),
    /// One of Testcord's small plugins (`ui_tweaks.rs`).
    UiTweak(backcord_core::tweaks::Tweak),
    SoundTriggers,
    Husk,
    PunishmentCommands,
    BetterBanReasons,
    /// A risky plug-in (`risky_plugins.rs`).
    Risky(super::risky_plugins::Risky),
    /// I Remember You's list (`people_plus.rs`).
    RememberYou,
    /// Status Alerts' and Local Edits' settings (`localedit.rs`).
    StatusAlerts,
    LocalEdits,
    /// A look plug-in (`look_plugins.rs`).
    Look(super::look_plugins::Look),
    /// One of the "text_extras" plug-ins (`text_extras_page.rs`).
    TextExtras(super::text_extras_page::TextExtras),
    /// One of the plug-ins of `view_extras_page.rs`.
    ViewExtras(super::view_extras_page::ViewExtras),
    /// One of the "mp4" plug-ins (`call_rules_page.rs`).
    CallRules(super::call_rules_page::CallRules),
    /// One of `guard_extras_page.rs`'s.
    GuardExtras(super::guard_extras_page::GuardExtras),
    /// A tool's settings (`tool_plugins.rs`).
    Tool(super::tool_plugins::Tool),
    /// One of the small tools' settings (`small_tools_page.rs`).
    SmallTools(super::small_tools_page::SmallTools),
    /// One of `image_extras_page.rs`'s.
    ImageExtras(super::image_extras_page::ImageExtras),
    /// One of the settings of `compose_extras_page.rs`.
    ComposeExtras(super::compose_extras_page::ComposeExtras),
    /// One of `reply_extras_page.rs`'s.
    ReplyExtras(super::reply_extras_page::ReplyExtras),
    /// One of the integrations' settings (`outside_services_page.rs`).
    OutsideServices(super::outside_services_page::OutsideServices),
    /// One of the inspect_tools plug-ins' settings (`inspect_tools_page.rs`).
    InspectTools(super::inspect_tools_page::InspectTools),
    /// Soundboard Log's, Voice Priority Ducking's or Network Diagnostic's
    /// settings (`call_extras_page.rs`).
    CallExtras(super::call_extras_page::CallExtras),
    /// One of `sound_extras_page.rs`'s.
    SoundExtras(super::sound_extras_page::SoundExtras),
    /// One of the "channel_extras" plug-ins' settings (`channel_extras_page.rs`).
    ChannelExtras(super::channel_extras_page::ChannelExtras),
    /// Solo media's or Solo testo's settings (`purge_plugins.rs`).
    AutoPurge(backcord_core::auto_purge::PurgeMode),
    /// One of the automation_extras plugins' settings (`automation_extras_page.rs`).
    AutomationExtras(super::automation_extras_page::AutomationExtras),
    /// One of the look and access plug-ins' settings (`look_extras_page.rs`).
    LookExtras(super::look_extras_page::LookExtras),
    /// One of the system tools' settings (`system_tools_page.rs`).
    SystemTools(super::system_tools_page::SystemTools),
    /// One of the "web_extras" plugins' settings (`web_extras_page.rs`).
    WebExtras(super::web_extras_page::WebExtras),
    /// One of the call tools' settings (`call_tools_page.rs`).
    CallTools(super::call_tools_page::CallTools),
    /// One of the "fun_extras" plug-ins' settings (`fun_extras_page.rs`).
    FunExtras(super::fun_extras_page::FunExtras),
    /// One of the developer tools' settings (`developer_tools_page.rs`).
    DeveloperTools(super::developer_tools_page::DeveloperTools),
    /// One of the ways to run BACKCORD beside its window (`outside_window_page.rs`).
    OutsideWindow(super::outside_window_page::OutsideWindow),
    /// A status or rich presence plug-in (`presence_plugins.rs`).
    Presence(super::presence_plugins::Plugin),
}

/// Whitelisted Emojis' card and dialog text.
const WHITELIST_ABOUT: &str =
    "Emoji in messages show as their :name: in plain text, but those on your list.";

/// GIF Transfer's card and dialog text.
const GIF_TRANSFER_ABOUT: &str = "Saves your favourite GIFs to a file, and adds those of a file to them: to keep a copy without Discord's limits, or to move them to another account. A list of links, one a line, can be added too.";

/// Sticker Blocker's card and dialog text.
const STICKER_BLOCKER_ABOUT: &str = "Hides the stickers you choose, here only: Block Sticker is in a message's menu, and a hidden one shows as a line. They're listed in its settings to take them out.";

/// Trigger Warning's card and dialog text.
const TRIGGER_WARNING_ABOUT: &str = "Covers pictures, videos and link previews as spoilers when their file name or link holds one of the words you choose: a click shows them.";

/// Solo Audio's card and dialog text.
const SOLO_AUDIO_ABOUT: &str = "In calls you hear only the people you choose here; everyone else is silent for you until you turn it off. They aren't told.";

/// Universal Volume's card and dialog text.
const UNIVERSAL_VOLUME_ABOUT: &str = "Plays everyone in your calls at the one volume you choose here, in place of each person's own, including those who join later. Turn it off and each person's volume comes back.";

/// Ignore Calls' card and dialog text.
const IGNORE_CALLS_ABOUT: &str = "Calls from the people and group DMs you choose here don't ring: the call still shows in the DM, to join if you want.";

/// Universal Volume's choices, on the volume sliders' scale.
const UNIVERSAL_LEVELS: [u32; 7] = [25, 50, 75, 100, 125, 150, 200];

/// Client Side Block's card and dialog text.
const CLIENT_BLOCK_ABOUT: &str = "Hides the people you choose here only, without blocking them on Discord: their messages leave every chat and they leave the member list. They aren't told.";

/// Collapsible UI's card and dialog text.
const COLLAPSIBLE_ABOUT: &str = "Focus View (the meditating person by the Inbox) hides more than the server list: the channel list, or your account card, as you choose here. Click it again to bring them back.";

/// Timezones' card and dialog text.
const TIMEZONES_ABOUT: &str = "Shows, beside a message's time, what time it was for its author where they live, for the people you give a timezone.";

/// Custom User Colors' card and dialog text.
const USER_COLORS_ABOUT: &str = "Gives the people you choose a colour of your own for their name in chat and in the member list, in place of their role's, only here.";

/// Block Keywords' card and dialog text.
const BLOCK_KEYWORDS_ABOUT: &str = "Hides messages that say one of the words you choose, in every channel and DM, only here. Turn it off to see them again.";

/// [`apply_av`] as the Virtual Camera may go: a call's camera goes off with
/// it. It went on with the file until it opened again, as at another
/// quality, and the real camera then took its place in the call unasked.
pub fn apply_virtual_camera(cx: &mut crate::ctx::Cx<'_>) {
    use backcord_core::voice::{CameraPhase, Command};
    let before = backcord_core::camera::is_virtual();
    apply_av(&cx.layout.prefs);
    let gone = before && !backcord_core::camera::is_virtual();
    if gone && cx.state().voice.camera_phase != CameraPhase::Off {
        cx.dispatch(backcord_core::application::Action::Voice(Command::Video(
            false,
        )));
    }
}

/// Hands the core and Discord's side the audio and video extras as
/// `prefs` has them, each off unless turned on.
pub fn apply_av(prefs: &crate::layout::Prefs) {
    super::risky_plugins::apply(prefs);
    super::guard_extras_page::apply(prefs);
    crate::automation_extras::configure(prefs);
    super::tool_plugins::apply(prefs);
    super::presence_plugins::apply(prefs);
    use backcord_core::backcord_discord::stream_connection;
    backcord_core::extras::set_screen_share_alert(prefs.screen_share_alert.unwrap_or(false));
    backcord_core::extras::set_silent_calls(prefs.silent_calls.unwrap_or(false));
    backcord_core::camera::set_virtual(
        prefs
            .virtual_camera_file
            .as_ref()
            .filter(|_| prefs.virtual_camera.unwrap_or(false))
            .map(std::path::PathBuf::from),
    );
    backcord_core::backcord_discord::message::set_unlock_embeds(
        prefs.unlock_embeds.unwrap_or(false),
    );
    backcord_core::extras::set_copy_anything(prefs.copy_anything.unwrap_or(true));
    backcord_core::extras::set_hidden_people(
        prefs.client_block.unwrap_or(false),
        prefs.client_blocked.as_deref().unwrap_or_default(),
    );
    backcord_core::extras::set_fast_pfp(prefs.fast_pfp.unwrap_or(false));
    for switch in TcSwitch::ALL {
        switch.apply(prefs);
    }
    backcord_core::volume::set_force_mono(prefs.force_mono.unwrap_or(false));
    backcord_core::volume::set_stereo_guard(prefs.stereo_guard.unwrap_or(false));
    backcord_core::volume::set_solo(if prefs.solo_audio.unwrap_or(false) {
        backcord_core::message_log::ids(prefs.solo_people.as_deref().unwrap_or_default())
    } else {
        Vec::new()
    });
    backcord_core::volume::set_universal(prefs.universal_volume.unwrap_or(false).then(|| {
        backcord_core::volume::from_slider(prefs.universal_volume_level.unwrap_or(100) as f32)
    }));
    backcord_core::extras::set_ignored_callers(
        prefs.ignore_calls.unwrap_or(false),
        prefs.ignored_callers.as_deref().unwrap_or_default(),
    );
    backcord_core::extras::set_camera_sounds(prefs.camera_sounds.unwrap_or(false));
    backcord_core::extras::set_open_in_app(prefs.open_in_app.unwrap_or(false));
    super::ui_tweaks::apply_tweaks(prefs);
    super::text_extras_page::apply(prefs);
    crate::writing_extras::watch();
    backcord_core::extras::set_favorite_media(prefs.favorite_media.unwrap_or(false));
    backcord_core::extras::set_office_preview(prefs.office_preview.unwrap_or(true));
    backcord_core::extras::set_fix_file_extensions(prefs.fix_file_extensions.unwrap_or(true));
    crate::media::set_no_mosaic(prefs.no_mosaic.unwrap_or(false));
    backcord_core::extras::set_embedded_urls(prefs.embedded_urls.unwrap_or(false));
    backcord_core::extras::set_block_keywords(
        prefs.block_keywords.unwrap_or(false),
        prefs.blocked_words.as_deref().unwrap_or_default(),
    );
    backcord_core::extras::set_voice_watch(prefs.voice_watch.unwrap_or(false));
    backcord_core::extras::set_new_channel_alerts(prefs.new_channel_alerts.unwrap_or(false));
    backcord_core::extras::set_hidden_flags(prefs.hidden_flags.unwrap_or(false));
    backcord_core::backcord_discord::name_history::set_on(prefs.name_history.unwrap_or(false));
    backcord_core::extras::set_local_nicknames(prefs.local_nicknames.unwrap_or(false));
    backcord_core::extras::set_mark_users(prefs.mark_users.unwrap_or(true));
    backcord_core::extras::set_soundboard_everywhere(prefs.soundboard_everywhere.unwrap_or(false));
    backcord_core::extras::set_free_voice_activity(prefs.free_voice_activity.unwrap_or(false));
    backcord_core::extras::set_typing_friends(prefs.typing_friends.unwrap_or(false));
    backcord_core::backcord_discord::unread::set_counts(prefs.unread_count_badge.unwrap_or(false));
    backcord_core::backcord_discord::peek::set_on(
        prefs.message_peek.unwrap_or(false) || prefs.ghosted.unwrap_or(false),
    );
    stream_connection::set_stream_bitrate(
        // On without a choice saved, it's the 10 the page shows.
        prefs
            .stream_bitrate_on
            .unwrap_or(false)
            .then(|| prefs.stream_bitrate.unwrap_or(10)),
    );
    let picture = prefs
        .custom_stream_preview
        .as_deref()
        .filter(|_| prefs.custom_stream_preview_on.unwrap_or(false))
        .map(std::path::Path::new);
    if let Err(why) = backcord_core::extras::set_custom_stream_preview(picture) {
        tracing::warn!(why, "Custom Stream Preview's picture wasn't taken");
    }
    super::tweaks::apply(prefs);
}

/// Hands Discord's side Local Decoration's SKU: none while it's off.
pub fn apply_local_decoration(prefs: &crate::layout::Prefs) {
    let sku = prefs
        .local_decoration
        .as_deref()
        .filter(|_| prefs.local_decoration_on.unwrap_or(false))
        .and_then(|sku| sku.parse().ok());
    backcord_core::backcord_discord::local_look::set_decoration(sku);
}

/// Message Logger's space for files, as `message_log::FILE_BUDGETS_MB`.
const LOG_SPACES: [&str; 5] = ["100 MB", "250 MB", "500 MB", "1 GB", "2 GB"];

/// Hands Discord's side the Custom Activity: none while it's off.
pub fn custom_activity(prefs: &crate::layout::Prefs) {
    let on = prefs.custom_activity.unwrap_or(false);
    backcord_core::extras::set_custom_activity(prefs.custom_activity_data.clone().filter(|_| on));
}

/// Hands Discord's side Music Rich Presence: none while it's off.
pub fn music_presence(prefs: &crate::layout::Prefs) {
    let on = prefs.music_presence.unwrap_or(false);
    backcord_core::extras::set_music_presence(prefs.music_presence_data.clone().filter(|_| on));
}

/// Music Rich Presence's services, in the order of their numbers.
const MUSIC_SERVICES: [&str; 2] = ["Last.fm", "ListenBrainz"];

/// Custom Activity's texts, in the order `Pref::CustomActivityText`
/// numbers them: each field's id, heading and placeholder.
pub(super) const ACTIVITY_FIELDS: [(&str, &str, &str); 19] = [
    ("activity-app", "APPLICATION ID", "Optional"),
    ("activity-name", "NAME", "The game or app it shows"),
    ("activity-details", "DETAILS", "The first line"),
    ("activity-details-url", "DETAILS LINK", "https://"),
    ("activity-state", "STATE", "The second line"),
    ("activity-state-url", "STATE LINK", "https://"),
    ("activity-stream", "STREAM LINK", "https://twitch.tv/..."),
    ("activity-start", "START", "HH:MM"),
    ("activity-end", "END", "HH:MM"),
    (
        "activity-large",
        "LARGE IMAGE",
        "https://i.imgur.com/abc123.png",
    ),
    (
        "activity-large-text",
        "LARGE IMAGE TEXT",
        "Shown when pointed at",
    ),
    (
        "activity-small",
        "SMALL IMAGE",
        "https://i.imgur.com/abc123.png",
    ),
    (
        "activity-small-text",
        "SMALL IMAGE TEXT",
        "Shown when pointed at",
    ),
    ("activity-button-one", "FIRST BUTTON", "Its text"),
    ("activity-button-one-url", "FIRST BUTTON LINK", "https://"),
    ("activity-button-two", "SECOND BUTTON", "Its text"),
    ("activity-button-two-url", "SECOND BUTTON LINK", "https://"),
    ("activity-party", "PARTY SIZE", "2"),
    ("activity-party-max", "PARTY MAX", "4"),
];

/// Custom Activity's types, as Discord numbers them.
const ACTIVITY_KINDS: [(&str, u8); 5] = [
    ("Playing", 0),
    ("Streaming", 1),
    ("Listening", 2),
    ("Watching", 3),
    ("Competing", 5),
];
const ACTIVITY_TIMES: [&str; 4] = ["None", "Since it's set", "Time of day", "From start to end"];

/// The text of Custom Activity's field at `field`.
fn activity_text(data: Option<&backcord_core::extras::CustomActivity>, field: usize) -> &str {
    let Some(data) = data else {
        return "";
    };
    match field {
        0 => &data.app_id,
        1 => &data.name,
        2 => &data.details,
        3 => &data.details_url,
        4 => &data.state,
        5 => &data.state_url,
        6 => &data.stream_url,
        7 => &data.start,
        8 => &data.end,
        9 => &data.large_image,
        10 => &data.large_text,
        11 => &data.small_image,
        12 => &data.small_text,
        13 => &data.button_one,
        14 => &data.button_one_url,
        15 => &data.button_two,
        16 => &data.button_two_url,
        17 => &data.party_size,
        18 => &data.party_max,
        _ => "",
    }
}

/// Writes `text` in Custom Activity's field at `field`; a party's
/// numbers and the application's id keep only digits.
pub(super) fn write_activity(
    data: &mut backcord_core::extras::CustomActivity,
    field: usize,
    text: String,
) {
    let digits = |text: &str| {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
    };
    match field {
        0 => data.app_id = digits(&text),
        1 => data.name = text,
        2 => data.details = text,
        3 => data.details_url = text,
        4 => data.state = text,
        5 => data.state_url = text,
        6 => data.stream_url = text,
        7 => data.start = text,
        8 => data.end = text,
        9 => data.large_image = text,
        10 => data.large_text = text,
        11 => data.small_image = text,
        12 => data.small_text = text,
        13 => data.button_one = text,
        14 => data.button_one_url = text,
        15 => data.button_two = text,
        16 => data.button_two_url = text,
        17 => data.party_size = digits(&text),
        18 => data.party_max = digits(&text),
        _ => {}
    }
}

/// Auto Voice Status's field's id.
pub const AUTO_STATUS_FIELD: &str = "auto-voice-status";

/// The status Auto Voice Status keeps: none while it's off or empty.
pub fn auto_voice_status(
    prefs: &crate::layout::Prefs,
) -> Option<backcord_core::application::AutoVoiceStatus> {
    use backcord_core::application::AutoVoiceStatus;
    prefs
        .auto_voice_status
        .unwrap_or(false)
        .then(|| AutoVoiceStatus {
            status: prefs.auto_voice_status_text.clone().unwrap_or_default(),
            plain: prefs.auto_voice_status_plain.clone().unwrap_or_default(),
            learn: prefs.auto_voice_status_learn.unwrap_or(false),
            excluded: AutoVoiceStatus::channels(
                prefs
                    .auto_voice_status_excluded
                    .as_deref()
                    .unwrap_or_default(),
            ),
        })
}

/// How wide a row of choices on a setting's card may be: all of it, so
/// longer languages' words don't run into each other.
const CARD_CHOICES: f32 = 450.0;
/// The narrowest page two plugin cards stand side by side in.
const CARDS_ABREAST: f32 = 560.0;

/// One setting on a card of its own in a feature's dialog: its title, what
/// it does, and its control.
fn setting_card<'a>(
    theme: &crate::theme::Theme,
    title: &'static str,
    description: Option<&'static str>,
    controls: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut body = column![text(title).size(16).font(BOLD).color(theme.text)].spacing(8);
    if let Some(description) = description {
        body = body.push(
            text(description)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
        );
    }
    let (ground, edge) = (theme.panel, theme.edge);
    container(body.extend(controls))
        .padding(12)
        .width(Length::Fill)
        .style(move |_| crate::style::panel(ground, edge, 8.0))
        .into()
}

/// The dialog's width.
const DIALOG: f32 = 560.0;

/// Emulate Platforms' platforms, by the index the preferences keep (none,
/// then `Emulated::ALL`'s), in the two rows its dialog shows them in.
const PLATFORM_ROWS: [[usize; 5]; 2] = [[0, 1, 2, 3, 9], [4, 5, 6, 7, 8]];
const PLATFORM_NAMES: [&str; 10] = [
    "Don't emulate",
    "Windows",
    "Linux",
    "macOS",
    "Android",
    "iOS",
    "Xbox",
    "PlayStation",
    "VR Headset",
    "Web",
];

/// How long after sending Auto Delete deletes: each choice's label and
/// milliseconds, in the two rows its dialog shows them in.
const AUTO_DELETE_AFTER: [(&str, u64); 8] = [
    ("30 seconds", 30_000),
    ("1 minute", 60_000),
    ("5 minutes", 300_000),
    ("15 minutes", 900_000),
    ("1 hour", 3_600_000),
    ("6 hours", 21_600_000),
    ("1 day", 86_400_000),
    ("7 days", 604_800_000),
];
/// Five minutes, unless chosen.
const AUTO_DELETE_DEFAULT: usize = 2;

/// The place in [`AUTO_DELETE_AFTER`] chosen.
fn auto_delete_after(prefs: &crate::layout::Prefs) -> usize {
    prefs
        .auto_delete_after
        .filter(|index| *index < AUTO_DELETE_AFTER.len())
        .unwrap_or(AUTO_DELETE_DEFAULT)
}

/// Hands Discord's side Auto Delete and its time: off unless turned on.
pub fn auto_delete(prefs: &crate::layout::Prefs) {
    let after = if prefs.auto_delete.unwrap_or(false) {
        AUTO_DELETE_AFTER[auto_delete_after(prefs)].1
    } else {
        0
    };
    let since = prefs.auto_delete_since.unwrap_or(0);
    backcord_core::extras::set_auto_delete(after, since);
}

/// Timed Messages' times: each choice's label and milliseconds.
const TIMED_AFTER: [(&str, u64); 8] = [
    ("5 seconds", 5_000),
    ("10 seconds", 10_000),
    ("30 seconds", 30_000),
    ("1 minute", 60_000),
    ("5 minutes", 300_000),
    ("1 hour", 3_600_000),
    ("1 day", 86_400_000),
    ("7 days", 604_800_000),
];
/// Thirty seconds, unless chosen.
const TIMED_DEFAULT: usize = 2;

fn timed_after(prefs: &crate::layout::Prefs) -> usize {
    prefs
        .timed_after
        .filter(|index| *index < TIMED_AFTER.len())
        .unwrap_or(TIMED_DEFAULT)
}

/// Hands the core Timed Messages' time: none while it's off.
pub fn timed_messages(prefs: &crate::layout::Prefs) {
    let after = if prefs.timed_messages.unwrap_or(false) {
        TIMED_AFTER[timed_after(prefs)].1
    } else {
        0
    };
    backcord_core::extras::set_timed_messages(after);
}

/// Auto-bump's field's id.
pub const AUTO_BUMP_FIELD: &str = "auto-bump-channel";

/// Hands Discord's side Auto-bump: on only with a channel's id written.
pub fn auto_bump(prefs: &crate::layout::Prefs) {
    use backcord_core::extras::{AutoBump, set_auto_bump};
    let channel = prefs
        .auto_bump_channel
        .as_deref()
        .and_then(backcord_core::extras::auto_bump_channel_id);
    set_auto_bump(
        channel
            .filter(|_| prefs.auto_bump.unwrap_or(false))
            .map(|channel| AutoBump {
                channel: channel.to_owned(),
                user: prefs.auto_bump_user.clone(),
                last_ms: prefs.auto_bump_last,
            }),
    );
}

/// Fake Nitro's emoji sizes, as `backcord_core::fake_nitro::SIZES` has them.
const FAKE_NITRO_SIZES: [&str; 6] = ["32", "48", "64", "96", "128", "160"];

/// The index of this computer's own system among Emulate Platforms'
/// platforms, which its switch says until another is chosen.
pub fn own_platform() -> usize {
    if cfg!(target_os = "windows") {
        1
    } else if cfg!(target_os = "macos") {
        3
    } else {
        2
    }
}

/// Hands Discord's side the platform Emulate Platforms says this account
/// is on, which its next identify sends.
pub fn emulate_platform(prefs: &crate::layout::Prefs) {
    use backcord_core::discord::Emulated;
    let platform = prefs
        .emulated_platform
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| Emulated::ALL.get(index).copied());
    backcord_core::discord::set_emulation(platform);
}

/// Relationship Notifier's removals, in the order its dialog lists them and
/// `Pref::RelationshipKind` numbers them: each switch's name and what it
/// tells of.
const RELATIONSHIP_KINDS: [(&str, &str); 5] = [
    (
        "Friends",
        "When a friend removes you or blocks you, and when someone accepts your friend request.",
    ),
    (
        "Friend requests",
        "When someone sends you a friend request, declines the one you sent, or withdraws theirs.",
    ),
    ("Group DMs", "When you're removed from a group DM."),
    (
        "Servers",
        "When you're kicked or banned from a server, or it's deleted.",
    ),
    (
        "While offline",
        "As BACKCORD starts, what changed while it was closed.",
    ),
];

/// Relationship Notifier's switches, each on unless turned off, in
/// [`RELATIONSHIP_KINDS`]' order.
fn relationship_switches(prefs: &crate::layout::Prefs) -> [bool; 5] {
    [
        prefs.relationship_friends,
        prefs.relationship_requests,
        prefs.relationship_groups,
        prefs.relationship_servers,
        prefs.relationship_offline,
    ]
    .map(|on| on.unwrap_or(true))
}

/// Hands the core the removals Relationship Notifier tells of: none while
/// it's off.
pub fn relationship_notifier(prefs: &crate::layout::Prefs) {
    use backcord_core::relationship_alerts::Kinds;
    let [friends, requests, groups, servers, offline] = relationship_switches(prefs);
    let kinds = if prefs.relationship_notifier.unwrap_or(true) {
        Kinds {
            friends,
            requests,
            groups,
            servers,
            offline,
        }
    } else {
        Kinds::NONE
    };
    backcord_core::extras::set_relationship_alerts(kinds);
}

/// Hands the core Fake Nitro and its settings: off unless turned on.
pub fn fake_nitro(prefs: &crate::layout::Prefs) {
    use backcord_core::extras::FakeNitro;
    backcord_core::extras::set_fake_nitro(FakeNitro {
        on: prefs.fake_nitro.unwrap_or(false),
        size: fake_nitro_size(prefs),
        masked: prefs.fake_nitro_masked.unwrap_or(true),
        received: prefs.fake_nitro_received.unwrap_or(true),
    });
}

/// The size Fake Nitro's emoji links ask for, as chosen.
fn fake_nitro_size(prefs: &crate::layout::Prefs) -> u16 {
    use backcord_core::fake_nitro::{DEFAULT_SIZE, SIZES};
    prefs
        .fake_nitro_size
        .and_then(|index| SIZES.get(index).copied())
        .unwrap_or(DEFAULT_SIZE)
}

/// The plugins' search field's id.
pub const PLUGIN_SEARCH: &str = "plugin-search";

/// Whether Plugins' search `query` finds a plugin, by its name or what it
/// does, as shown; every plugin for an empty one.
pub fn plugin_found(query: &str, name: &str, description: &str) -> bool {
    query.trim().is_empty()
        || plugin_named(query, name)
        || within(&description.to_lowercase(), &query.trim().to_lowercase())
        || within(
            &backcord_core::name_search::fold(description),
            &backcord_core::name_search::fold(query),
        )
}

/// Whether `query` finds a plugin by its name: every word of it there, in
/// any order, whatever the case and the accents.
fn plugin_named(query: &str, name: &str) -> bool {
    let words = backcord_core::name_search::fold(query);
    let folded = backcord_core::name_search::fold(name);
    within(&name.to_lowercase(), &query.trim().to_lowercase())
        || (!words.is_empty() && words.split(' ').all(|word| folded.contains(word)))
}

fn within(text: &str, words: &str) -> bool {
    !words.is_empty() && text.contains(words)
}

/// Whether `query` is a plugin's English name, as its switch `flip` is
/// called in the code (`FakeNitro` for "fake nitro"): someone who read of
/// it in English finds it in any language.
fn plugin_keyed(query: &str, flip: &Pref) -> bool {
    let mut words = backcord_core::name_search::fold(query);
    words.retain(|letter| letter != ' ');
    words.len() > 3
        && format!("{flip:?}")
            .to_lowercase()
            .split(|letter: char| !letter.is_alphanumeric())
            .any(|part| !matches!(part, "true" | "false" | "setting") && part.contains(&words))
}

fn show(extra: Option<Extra>) -> Message {
    Message::Settings(Event::Extra(extra))
}

/// The sections of Plugins, in the order they show: each card goes in the
/// one its switch belongs to ([`PluginGroup::of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginGroup {
    Writing,
    Reading,
    People,
    Notifications,
    Servers,
    Voice,
    Streams,
    Media,
    Activity,
    Profile,
    Tools,
}

impl PluginGroup {
    pub const ALL: [PluginGroup; 11] = [
        PluginGroup::Writing,
        PluginGroup::Reading,
        PluginGroup::People,
        PluginGroup::Notifications,
        PluginGroup::Servers,
        PluginGroup::Voice,
        PluginGroup::Streams,
        PluginGroup::Media,
        PluginGroup::Activity,
        PluginGroup::Profile,
        PluginGroup::Tools,
    ];

    /// The section's key, as `layout.json` keeps it folded.
    pub fn key(self) -> &'static str {
        match self {
            PluginGroup::Writing => "writing",
            PluginGroup::Reading => "reading",
            PluginGroup::People => "people",
            PluginGroup::Notifications => "notifications",
            PluginGroup::Servers => "servers",
            PluginGroup::Voice => "voice",
            PluginGroup::Streams => "streams",
            PluginGroup::Media => "media",
            PluginGroup::Activity => "activity",
            PluginGroup::Profile => "profile",
            PluginGroup::Tools => "tools",
        }
    }

    /// The section's heading, in English for [`backcord_iced_kit::i18n::tr`].
    pub fn title(self) -> &'static str {
        match self {
            PluginGroup::Writing => "Writing and sending",
            PluginGroup::Reading => "Messages and chat",
            PluginGroup::People => "People and friends",
            PluginGroup::Notifications => "Notification plugins",
            PluginGroup::Servers => "Servers and lists",
            PluginGroup::Voice => "Voice and calls",
            PluginGroup::Streams => "Streams and camera",
            PluginGroup::Media => "Media and files",
            PluginGroup::Activity => "Status and activity",
            PluginGroup::Profile => "Profile and Nitro",
            PluginGroup::Tools => "Other tools",
        }
    }

    /// The section of the card whose switch is `flip`; none for a switch
    /// no section names yet, which then shows under Other Tools (a test
    /// checks every card has one).
    pub fn of(flip: &Pref) -> Option<Self> {
        use super::quick_tools::Setting as Quick;
        Some(match flip {
            Pref::UiTweak(tweak, _) => super::ui_tweaks::group(*tweak),
            Pref::ChatExtras(setting) => super::chat_extras_page::group(setting),
            Pref::QuickTools(Quick::GameActivityToggle(..)) => PluginGroup::Activity,
            Pref::Composing(..)
            | Pref::ComposePlus(..)
            | Pref::Sendguard(..)
            | Pref::QuickTools(..)
            | Pref::SplitLongMessages(..)
            | Pref::WordSuggestions(..)
            | Pref::SendQueue(..)
            | Pref::LongAsFile(..)
            | Pref::TimedMessages(..)
            | Pref::QuoteImage(..)
            | Pref::ShareTyping(..)
            | Pref::FakeTyping(..)
            | Pref::GifCollections(..)
            | Pref::EmbeddedUrls(..)
            | Pref::FunCommands(..)
            | Pref::SentFromMyUname(..)
            | Pref::KeyboardSounds(..)
            | Pref::KeyboardSwitch(..)
            | Pref::KeyboardVolume(..)
            | Pref::AutoDelete(..) => PluginGroup::Writing,
            Pref::MessageLogger(..)
            | Pref::AntiAntilog(..)
            | Pref::RevealLinks(..)
            | Pref::MessageLinkPreviews(..)
            | Pref::ShowMeYourName(..)
            | Pref::RolesInChat(..)
            | Pref::StaffTags(..)
            | Pref::RoleColorsEverywhere(..)
            | Pref::ClickableRoles(..)
            | Pref::CopyAnything(..)
            | Pref::UnlockEmbeds(..)
            | Pref::ChannelGallery(..)
            | Pref::Tc(..)
            | Pref::AutoTranslate(..)
            | Pref::FloatingNotes(..)
            | Pref::BlurNsfw(..)
            | Pref::OpenInApp(..)
            | Pref::FavoriteMedia(..)
            | Pref::ImageFilename(..)
            | Pref::NoMosaic(..)
            | Pref::HideMedia(..)
            | Pref::StickerBlocker(..)
            | Pref::TriggerWarning(..)
            | Pref::CollapsibleUi(..)
            | Pref::BlockKeywords(..)
            | Pref::NewUserIndicator(..)
            | Pref::Moyai(..)
            | Pref::SoundTriggers(..)
            | Pref::Animalese(..)
            | Pref::Husk(..)
            | Pref::WebVideos(..) => PluginGroup::Reading,
            Pref::LocalNicknames(..)
            | Pref::MarkUsers(..)
            | Pref::NameHistory(..)
            | Pref::TypingFriends(..)
            | Pref::HiddenFlags(..)
            | Pref::KeepNickname(..)
            | Pref::RelationshipNotifier(..)
            | Pref::ClientBlock(..)
            | Pref::FastPfp(..)
            | Pref::Modes(..)
            | Pref::ProfileSets(..)
            | Pref::StatusPresets(..)
            | Pref::Timezones(..)
            | Pref::CustomUserColors(..)
            | Pref::Ghosted(..)
            | Pref::PunishmentCommands(..)
            | Pref::BetterBanReasons(..)
            | Pref::BulkActions(..)
            | Pref::ProfilePlugins(..)
            | Pref::PeoplePlus(..) => PluginGroup::People,
            Pref::NotifyPlugin(..) | Pref::NewChannelAlerts(..) => PluginGroup::Notifications,
            Pref::ShowHiddenChannels(..)
            | Pref::PermissionsViewer(..)
            | Pref::AutoBump(..)
            | Pref::HideServers(..)
            | Pref::ServerPinner(..)
            | Pref::ServerInfo(..)
            | Pref::MuteAllServers(..)
            | Pref::UnreadCountBadge(..)
            | Pref::FastDeleteChannels(..)
            | Pref::MessagePeek(..)
            | Pref::ServerPlugins(..) => PluginGroup::Servers,
            Pref::AntiDisconnect(..)
            | Pref::RejoinVoice(..)
            | Pref::FollowVoice(..)
            | Pref::AutoUnmute(..)
            | Pref::AutoVoiceStatus(..)
            | Pref::AntiGroupCall(..)
            | Pref::RoomMode(..)
            | Pref::SummonHenchmen(..)
            | Pref::NoPushToTalk(..)
            | Pref::VoiceNarrator(..)
            | Pref::VoiceStats(..)
            | Pref::CallTimer(..)
            | Pref::InstantScreenshare(..)
            | Pref::VoiceChannelSearch(..)
            | Pref::FriendsInVoice(..)
            | Pref::VcPanelSettings(..)
            | Pref::FreeVoiceActivity(..)
            | Pref::SoundboardEverywhere(..)
            | Pref::VoiceWatch(..)
            | Pref::SilentCalls(..)
            | Pref::SoundPad(..)
            | Pref::VoiceChatUtilities(..)
            | Pref::StaffScanner(..)
            | Pref::UserVoiceShow(..)
            | Pref::ForceMono(..)
            | Pref::SoloAudio(..)
            | Pref::UniversalVolume(..)
            | Pref::SysplusKeepAwake(..)
            | Pref::StereoGuard(..)
            | Pref::IgnoreCalls(..)
            | Pref::CameraSounds(..)
            | Pref::FakeMuteDetector(..)
            | Pref::DisableCameras(..)
            | Pref::VoiceDoubleClick(..)
            | Pref::FullAvatarTiles(..)
            | Pref::ClickToUnmute(..)
            | Pref::RandomVoice(..)
            | Pref::MicTestButton(..)
            | Pref::RecordMic(..)
            | Pref::VoiceButtons(..) => PluginGroup::Voice,
            Pref::StreamPeek(..)
            | Pref::StreamProof(..)
            | Pref::ScreenShareAlert(..)
            | Pref::VirtualCamera(..)
            | Pref::StreamBitrateOn(..)
            | Pref::StreamPreviewOn(..)
            | Pref::BiggerStreamPreview(..) => PluginGroup::Streams,
            Pref::OriginalImages(..)
            | Pref::ReverseImageSearch(..)
            | Pref::SaveAllAttachments(..)
            | Pref::ZipPreview(..)
            | Pref::PdfPreview(..)
            | Pref::OfficePreview(..)
            | Pref::FixFileExtensions(..)
            | Pref::CopyFileContents(..)
            | Pref::VoiceDownload(..)
            | Pref::GifTransfer(..)
            | Pref::AutoZip(..)
            | Pref::SplitFiles(..)
            | Pref::ShrinkFiles(..)
            | Pref::FileHosts(..)
            | Pref::ViewIcons(..)
            | Pref::VideoDownload(..)
            | Pref::PictureInPicture(..) => PluginGroup::Media,
            Pref::Questify(..)
            | Pref::BadgeFarmer(..)
            | Pref::PlatformIndicators(..)
            | Pref::EmulatePlatforms(..)
            | Pref::CustomActivity(..)
            | Pref::MusicPresence(..)
            | Pref::StatusCycler(..) => PluginGroup::Activity,
            Pref::FakeNitro(..)
            | Pref::BadgeSpoofer(..)
            | Pref::LocalDecoration(..)
            | Pref::LarpCord(..)
            | Pref::ContextLarp(..) => PluginGroup::Profile,
            Pref::AccountWindows(..)
            | Pref::ChatWin(..)
            | Pref::LinkCheck(..)
            | Pref::Snowfall(..)
            | Pref::CursorBuddy(..) => PluginGroup::Tools,
            Pref::Tweak(super::tweaks::Setting::On(tweak, _)) => tweak.group(),
            Pref::LocalEdit(setting) => setting.group(),
            Pref::Risky(super::risky_plugins::Setting::On(risky, _)) => risky.group(),
            Pref::Look(super::look_plugins::Setting::On(look, _)) => look.group(),
            Pref::TextExtras(super::text_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::ViewExtras(super::view_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::CallRules(super::call_rules_page::Setting::On(call_rules, _)) => {
                call_rules.group()
            }
            Pref::GuardExtras(super::guard_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::Tools(super::tool_plugins::Setting::On(tool, _)) => tool.group(),
            Pref::SmallTools(super::small_tools_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::ImageExtras(super::image_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::ComposeExtras(super::compose_extras_page::Setting::On(plugin, _)) => {
                plugin.group()
            }
            Pref::ReplyExtras(super::reply_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::OutsideServices(super::outside_services_page::Setting::On(plugin, _)) => {
                plugin.group()
            }
            Pref::InspectTools(super::inspect_tools_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::CallExtras(super::call_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::SoundExtras(super::sound_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::ChannelExtras(super::channel_extras_page::Setting::On(plugin, _)) => {
                plugin.group()
            }
            Pref::AutoPurge(super::purge_plugins::Setting::On(..)) => PluginGroup::Reading,
            Pref::AutomationExtras(super::automation_extras_page::Setting::On(plugin, _)) => {
                plugin.group()
            }
            Pref::LookExtras(super::look_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::SystemTools(super::system_tools_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::WebExtras(super::web_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::CallTools(super::call_tools_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::FunExtras(super::fun_extras_page::Setting::On(plugin, _)) => plugin.group(),
            Pref::DeveloperTools(super::developer_tools_page::Setting::On(plugin, _)) => {
                plugin.group()
            }
            Pref::OutsideWindow(super::outside_window_page::Setting::On(plugin, _)) => {
                plugin.group()
            }
            Pref::Presence(super::presence_plugins::Setting::On(plugin, _)) => plugin.group(),
            _ => return None,
        })
    }
}

/// A plugin card: the section it goes in, whether it's on, and the card
/// laid out, unless the search leaves it out.
pub(super) struct Card<'a> {
    group: PluginGroup,
    /// The page it shows on besides Plugins' search (`plugin_homes.rs`).
    home: Option<crate::settings::Section>,
    on: bool,
    /// Plugin Stars: shown first, under Starred.
    starred: bool,
    /// The search finds it by its name: it shows before those found by
    /// what they do.
    named: bool,
    element: Option<Element<'a, Message>>,
}

/// A plugin card's switch, as the command palette lists it: the card's
/// name, whether it's on, and the preference that flips it.
#[derive(Clone, Debug)]
pub struct PluginSwitch {
    pub name: String,
    pub on: bool,
    pub flip: Pref,
}

thread_local! {
    /// The plugin cards' switches, gathered while [`list_plugins`] lays
    /// out Plugins; none otherwise.
    static LISTED: std::cell::RefCell<Option<Vec<PluginSwitch>>> =
        const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// The page whose own plugin cards are being laid out, which Plugins'
    /// search doesn't narrow; none for Plugins itself.
    static HOMED: std::cell::Cell<Option<crate::settings::Section>> =
        const { std::cell::Cell::new(None) };
}

impl<'a> Page<'a> {
    /// Tools: the plugins that are tools of their own.
    pub(in crate::settings) fn tools_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut parts = vec![form::note(
            theme,
            backcord_iced_kit::i18n::tr(
                "Tools that work beside your chats: each starts off until you turn it on, and its gear opens its settings.",
            ),
        )];
        parts.extend(self.homed_plugins(crate::settings::Section::Tools));
        form::page(parts)
    }

    /// One of Backy's pages (`backy.rs`): Backy Scanner, Backy Presence
    /// Lab, Backy Send Trail or Stalking.
    pub(in crate::settings) fn backy_page(
        self,
        section: crate::settings::Section,
    ) -> Element<'a, Message> {
        form::page(crate::backy::page(&self.s.backy, section, self.cx))
    }

    /// The plugin cards at home on `section` (`plugin_homes.rs`), two to a
    /// row under a Plugins heading; none for a page without any.
    pub(in crate::settings) fn homed_plugins(
        self,
        section: crate::settings::Section,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        HOMED.set(Some(section));
        let cards: Vec<Element<'a, Message>> = self
            .plugin_cards()
            .into_iter()
            .filter(|card| card.home == Some(section))
            .filter_map(|card| card.element)
            .collect();
        HOMED.set(None);
        if cards.is_empty() {
            return Vec::new();
        }
        let mut grid = column![].spacing(12);
        grid = grid.extend(self.card_rows(cards));
        vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Plugins")),
            grid.into(),
        ]
    }
}

/// The switches of the plugin cards `lay_out` lays out, in their order.
/// Plugins is the one list of them, so a card added there is in the
/// command palette too.
pub fn list_plugins(lay_out: impl FnOnce()) -> Vec<PluginSwitch> {
    LISTED.set(Some(Vec::new()));
    lay_out();
    LISTED.take().unwrap_or_default()
}

impl<'a> Page<'a> {
    /// The plugin cards' rows: two to a row, or one where the page has no
    /// room for two (a small window, or a large zoom), whose words broke.
    fn card_rows(self, cards: Vec<Element<'a, Message>>) -> Vec<Element<'a, Message>> {
        if crate::settings::page_room(self.cx.look.window) < CARDS_ABREAST {
            return cards;
        }
        let mut rows = Vec::with_capacity(cards.len().div_ceil(2));
        let mut cards = cards.into_iter();
        while let Some(first) = cards.next() {
            let second = cards
                .next()
                .unwrap_or_else(|| Space::new().width(Length::Fill).into());
            rows.push(row![first, second].spacing(12).into());
        }
        rows
    }

    pub(super) fn plugin_cards(self) -> Vec<Card<'a>> {
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let roles = prefs.clickable_roles.unwrap_or(true);
        let permissions = prefs.permissions_viewer.unwrap_or(true);
        let icons = prefs.view_icons.unwrap_or(true);
        let proof = prefs.stream_proof.unwrap_or(true);
        let logger = prefs.message_logger.unwrap_or(true);
        let split_long = prefs.split_long_messages.unwrap_or(true);
        let send_queue = prefs.send_queue.unwrap_or(true);
        let original_images = prefs.original_images.unwrap_or(true);
        let reverse_image_search = prefs.reverse_image_search.unwrap_or(false);
        let save_all_attachments = prefs.save_all_attachments.unwrap_or(true);
        let zip_preview = prefs.zip_preview.unwrap_or(true);
        let split_files = prefs.split_files.unwrap_or(false);
        let shrink_files = prefs.shrink_files.unwrap_or(true);
        let account_windows = prefs.account_windows.unwrap_or(false);
        let reveal_links = prefs.reveal_links.unwrap_or(false);
        let show_names = prefs.show_me_your_name.unwrap_or(false);
        let roles_in_chat = prefs.roles_in_chat.unwrap_or(false);
        let staff_tags = prefs.staff_tags.unwrap_or(false);
        let long_as_file = prefs.long_as_file.unwrap_or(false);
        let stream_peek = prefs.stream_peek.unwrap_or(false);
        let quote_image = prefs.quote_image.unwrap_or(false);
        let timed = prefs.timed_messages.unwrap_or(false);
        let local_decoration = prefs.local_decoration_on.unwrap_or(false);
        let larpcord = crate::larpcord::on(prefs);
        let context_larp = crate::larpcord::context_larp_on(prefs);
        let role_colors = prefs.role_colors_everywhere.unwrap_or(false);
        let voice_narrator = prefs.voice_narrator.unwrap_or(false);
        let voice_stats = prefs.voice_stats.unwrap_or(false);
        let call_timer = prefs.call_timer.unwrap_or(true);
        let voice_search = prefs.voice_channel_search.unwrap_or(false);
        let friends_in_voice = prefs.friends_in_voice.unwrap_or(false);
        let vc_panel = prefs.vc_panel_settings.unwrap_or(false);
        let auto_zip = prefs.auto_zip.unwrap_or(false);
        let file_hosts = prefs.file_hosts.unwrap_or(false);
        let pdf_preview = prefs.pdf_preview.unwrap_or(true);
        let link_check = prefs.link_check.unwrap_or(true);
        let picture_in_picture = prefs.picture_in_picture.unwrap_or(true);
        let silent = !prefs.share_typing.unwrap_or(false);
        let no_ptt = prefs.no_push_to_talk.unwrap_or(true);
        let platforms = prefs.show_platforms.unwrap_or(true);
        let emulating = prefs.emulated_platform.unwrap_or(0) != 0;
        let anti_disconnect = prefs.anti_disconnect.unwrap_or(false);
        let rejoin_voice = prefs.rejoin_voice.unwrap_or(true);
        let follow = prefs.follow_voice.unwrap_or(true);
        let auto_unmute = prefs.auto_unmute.unwrap_or(false);
        let auto_status = prefs.auto_voice_status.unwrap_or(false);
        let custom_activity = prefs.custom_activity.unwrap_or(false);
        let music_presence = prefs.music_presence.unwrap_or(false);
        let keep_nickname = prefs.keep_nickname.unwrap_or(false);
        let anti_group_call = prefs.anti_group_call.unwrap_or(false);
        let room_mode = prefs.room_mode.unwrap_or(false);
        let summon_henchmen = prefs.summon_henchmen.unwrap_or(false);
        let auto_delete = prefs.auto_delete.unwrap_or(false);
        let auto_bump = prefs.auto_bump.unwrap_or(false);
        let message_links = prefs.message_link_previews.unwrap_or(true);
        let web_videos = crate::web_video::enabled(prefs);
        let hidden = prefs.show_hidden_channels;
        let relationships = prefs.relationship_notifier.unwrap_or(true);
        let fake_nitro = prefs.fake_nitro.unwrap_or(false);
        let badge_spoofer = prefs.badge_spoofer.unwrap_or(false);
        let share_alert = prefs.screen_share_alert.unwrap_or(false);
        let silent_calls = prefs.silent_calls.unwrap_or(false);
        let virtual_camera = prefs.virtual_camera.unwrap_or(false);
        let unlock_embeds = prefs.unlock_embeds.unwrap_or(false);
        let copy_anything = prefs.copy_anything.unwrap_or(true);
        let voice_watch = prefs.voice_watch.unwrap_or(false);
        let video_download = prefs.video_download.unwrap_or(false);
        let new_channel_alerts = prefs.new_channel_alerts.unwrap_or(false);
        let hidden_flags = prefs.hidden_flags.unwrap_or(false);
        let fake_typing = prefs.fake_typing.unwrap_or(false);
        let name_history = prefs.name_history.unwrap_or(false);
        let local_nicknames = prefs.local_nicknames.unwrap_or(false);
        let mark_users = prefs.mark_users.unwrap_or(true);
        let soundboard_everywhere = prefs.soundboard_everywhere.unwrap_or(false);
        let bulk_actions = prefs.bulk_actions.unwrap_or(false);
        let free_voice_activity = prefs.free_voice_activity.unwrap_or(false);
        let stream_bitrate = prefs.stream_bitrate_on.unwrap_or(false);
        let stream_preview = prefs.custom_stream_preview_on.unwrap_or(false);
        let soundpad = prefs.soundpad.unwrap_or(false);
        let status_cycler = prefs.status_cycler.unwrap_or(false);
        let typing_friends = prefs.typing_friends.unwrap_or(false);
        let hide_servers = prefs.hide_servers.unwrap_or(false);
        let server_pinner = prefs.server_pinner.unwrap_or(false);
        let unread_counts = prefs.unread_count_badge.unwrap_or(false);
        let message_peek = prefs.message_peek.unwrap_or(false);
        let user_voice_show = prefs.user_voice_show.unwrap_or(false);
        let channel_gallery = prefs.channel_gallery.unwrap_or(true);
        let auto_translate = prefs.auto_translate.unwrap_or(false);
        let floating_notes = prefs.floating_notes.unwrap_or(false);
        let fun_commands = prefs.fun_commands.unwrap_or(false);
        let sent_from = prefs.sent_from.unwrap_or(false);
        let keyboard_sounds = prefs.keyboard_sounds.unwrap_or(false);
        let moyai = prefs.moyai.unwrap_or(false);
        let sound_triggers = prefs.sound_triggers.unwrap_or(false);
        let animalese = prefs.animalese.unwrap_or(false);
        let husk = prefs.husk.unwrap_or(false);
        let snowfall = prefs.snowfall.unwrap_or(false);
        let cursor_buddy = prefs.cursor_buddy.unwrap_or(false);
        let ghosted = prefs.ghosted.unwrap_or(false);
        let punishment_commands = prefs.punishment_commands.unwrap_or(false);
        let better_ban_reasons = prefs.better_ban_reasons.unwrap_or(false);
        let fast_delete_channels = prefs.fast_delete_channels.unwrap_or(false);
        let voice_chat_utilities = prefs.voice_chat_utilities.unwrap_or(false);
        let staff_scanner = prefs.staff_scanner.unwrap_or(false);
        let fast_pfp = prefs.fast_pfp.unwrap_or(false);
        let blur_nsfw = prefs.blur_nsfw.unwrap_or(false);
        let open_in_app = prefs.open_in_app.unwrap_or(false);
        let gif_collections_on = prefs.gif_collections_on.unwrap_or(false);
        let favorite_media = prefs.favorite_media.unwrap_or(false);
        let office_preview = prefs.office_preview.unwrap_or(true);
        let fix_file_extensions = prefs.fix_file_extensions.unwrap_or(true);
        let copy_file_contents = prefs.copy_file_contents.unwrap_or(true);
        let voice_download = prefs.voice_download.unwrap_or(true);
        let image_filename = prefs.image_filename.unwrap_or(true);
        let no_mosaic = prefs.no_mosaic.unwrap_or(false);
        let gif_transfer = prefs.gif_transfer.unwrap_or(false);
        let hide_media = prefs.hide_media.unwrap_or(false);
        let sticker_blocker = prefs.sticker_blocker.unwrap_or(false);
        let trigger_warning = prefs.trigger_warning.unwrap_or(false);
        let modes_on = prefs.modes_on.unwrap_or(false);
        let profile_sets = prefs.profile_sets.unwrap_or(false);
        let status_presets_on = prefs.status_presets_on.unwrap_or(false);
        let instant_screenshare = prefs.instant_screenshare.unwrap_or(false);
        let embedded_urls = prefs.embedded_urls.unwrap_or(false);
        let server_info = prefs.server_info.unwrap_or(false);
        let block_keywords = prefs.block_keywords.unwrap_or(false);
        let custom_user_colors = prefs.custom_user_colors.unwrap_or(false);
        let timezones = prefs.timezones.unwrap_or(false);
        let collapsible_ui = prefs.collapsible_ui.unwrap_or(false);
        let client_block = prefs.client_block.unwrap_or(false);
        let force_mono = prefs.force_mono.unwrap_or(false);
        let solo_audio = prefs.solo_audio.unwrap_or(false);
        let universal_volume = prefs.universal_volume.unwrap_or(false);
        let stereo_guard = prefs.stereo_guard.unwrap_or(false);
        let ignore_calls = prefs.ignore_calls.unwrap_or(false);
        let camera_sounds = prefs.camera_sounds.unwrap_or(false);
        let fake_mute_detector = prefs.fake_mute_detector.unwrap_or(false);
        let disable_cameras = prefs.disable_cameras.unwrap_or(false);
        let voice_double_click = prefs.voice_double_click.unwrap_or(false);
        let full_avatar_tiles = prefs.full_avatar_tiles.unwrap_or(false);
        let click_to_unmute = prefs.click_to_unmute.unwrap_or(false);
        let random_voice = prefs.random_voice.unwrap_or(false);
        let mic_test_button = prefs.mic_test_button.unwrap_or(true);
        let record_mic = prefs.record_mic.unwrap_or(false);
        let bigger_stream_preview = prefs.bigger_stream_preview.unwrap_or(false);
        let voice_buttons = prefs.voice_buttons.unwrap_or(false);
        let new_user_indicator = prefs.new_user_indicator.unwrap_or(true);
        let mute_all_servers = prefs.mute_all_servers.unwrap_or(false);
        let questify = crate::questify::on(prefs);
        let badge_farmer = prefs.badge_farmer.unwrap_or(false);
        let cards: Vec<Card<'a>> = [
            self.plugin(
                tr("Questify"),
                tr("Enhances Quests: a Quests button with the count of unclaimed Quests, notifications of new and completed Quests, tile colours, sorting by status, ignored Quests and auto-enroll."),
                questify,
                Pref::Questify(!questify),
                Some(Extra::Questify),
            ),
            self.plugin(
                tr("BadgeFarmer"),
                tr("Discord's Game Time and Game Variety badges: shows games as played with the heartbeats Discord counts, claims unused games for Variety, and shows your progress on all three activity badges."),
                badge_farmer,
                Pref::BadgeFarmer(!badge_farmer),
                Some(Extra::BadgeFarmer),
            ),
            self.plugin(
                tr("Platform Indicators"),
                tr("Shows the platforms people are online on (desktop, phone, web, console, VR) beside their names in the member list, DMs, friends, messages, profiles and voice channels, coloured by their status."),
                platforms,
                Pref::PlatformIndicators(!platforms),
                None,
            ),
            self.plugin(
                tr("Emulate Platforms"),
                tr("Chooses the platform Discord sees you on."),
                emulating,
                Pref::EmulatePlatforms(!emulating),
                Some(Extra::EmulatePlatforms),
            ),
            self.plugin(
                tr("Anti-Disconnect"),
                tr("Joins the voice channel you were disconnected from again at once, while it's still there and you may join it."),
                anti_disconnect,
                Pref::AntiDisconnect(!anti_disconnect),
                None,
            ),
            self.plugin(
                tr("Rejoin Voice"),
                tr("When BACKCORD restarts, crashes or is closed while you're in a server's voice channel, it joins that channel again as soon as Discord is connected. Leaving the channel yourself forgets it."),
                rejoin_voice,
                Pref::RejoinVoice(!rejoin_voice),
                None,
            ),
            self.plugin(
                tr("Follow"),
                tr("Adds Follow to people's menus: you join each voice channel they go to, in servers you share with them, until you turn it off."),
                follow,
                Pref::FollowVoice(!follow),
                None,
            ),
            self.plugin(
                tr("Auto Unmute"),
                tr("When a server mutes or deafens you in a voice channel where you may mute and deafen members, undoes it at once."),
                auto_unmute,
                Pref::AutoUnmute(!auto_unmute),
                None,
            ),
            self.plugin(
                tr("Custom Activity"),
                tr("Shows a Rich Presence you make on your profile: a game, a stream, music, a show or a match, with two lines, times, pictures, a party and two buttons."),
                custom_activity,
                Pref::CustomActivity(!custom_activity),
                Some(Extra::CustomActivity),
            ),
            self.plugin(
                tr("Music Rich Presence"),
                tr("Shows the song Last.fm or ListenBrainz says you're listening to as Listening on your profile, with its artist, album, cover and a button to it, gone once you stop."),
                music_presence,
                Pref::MusicPresence(!music_presence),
                Some(Extra::MusicPresence),
            ),
            self.plugin(
                tr("Auto Voice Status"),
                tr("Whenever the status of the voice channel you're in is empty or changed, puts back the one you chose, with its emoji and formatting, where you may set it."),
                auto_status,
                Pref::AutoVoiceStatus(!auto_status),
                Some(Extra::AutoVoiceStatus),
            ),
            self.plugin(
                tr("Anti Nickname Change"),
                tr("When someone else changes your nickname in a server where you may change your own, sets it back at once. A change you make on another device is set back too."),
                keep_nickname,
                Pref::KeepNickname(!keep_nickname),
                None,
            ),
            self.plugin(
                tr("Anti Group Call"),
                tr("Group DM calls don't ring you. When a call starts in a group DM, you leave the call and the group at once, without a message saying you left. Turn it off to call a group yourself."),
                anti_group_call,
                Pref::AntiGroupCall(!anti_group_call),
                None,
            ),
            self.plugin(
                tr("Room mode"),
                tr("Hear the people in a call from where you put them around you: a button in the call opens a square where you drag their faces left, right, ahead or behind, with a room's reverb under it. Works best with headphones."),
                room_mode,
                Pref::RoomMode(!room_mode),
                None,
            ),
            self.plugin(
                tr("Summon Henchmen"),
                tr("A button in Discord calls, beside the soundboard: your other saved accounts join your voice channel to keep you company, and a press again dismisses them. A right click chooses who comes, and whether they stay, show a camera or go live. In a message's menu they also react with all its reactions at once, or take them back."),
                summon_henchmen,
                Pref::SummonHenchmen(!summon_henchmen),
                None,
            ),
            self.plugin(
                tr("Auto Delete"),
                tr("Deletes the messages you send, anywhere, once they're as old as you choose. Those due while BACKCORD is closed go when it next connects."),
                auto_delete,
                Pref::AutoDelete(!auto_delete),
                Some(Extra::AutoDelete),
            ),
            self.plugin(
                tr("Auto-bump"),
                tr("Sends DISBOARD's /bump in the channel you choose every two hours, while you're connected. Against Discord's and DISBOARD's terms: use it at your own risk."),
                auto_bump,
                Pref::AutoBump(!auto_bump),
                Some(Extra::AutoBump),
            ),
            self.plugin(
                tr("Show Hidden Channels"),
                tr("Shows the channels you can't access, with a lock: their names, and who's in the voice ones."),
                hidden,
                Pref::ShowHiddenChannels(!hidden),
                None,
            ),
            self.plugin(
                tr("Clickable Roles"),
                tr("Click on roles in user profiles to see which members have them."),
                roles,
                Pref::ClickableRoles(!roles),
                None,
            ),
            self.plugin(
                tr("Permissions Viewer"),
                tr("Adds Permissions to the menus of members, servers and channels, and to a role's card: what they may do there, and which role or channel override gives or takes each permission."),
                permissions,
                Pref::PermissionsViewer(!permissions),
                None,
            ),
            self.plugin(
                tr("No Push To Talk"),
                tr("Bypasses the push-to-talk requirement for voice activity in channels that enforce it."),
                no_ptt,
                Pref::NoPushToTalk(!no_ptt),
                None,
            ),
            self.plugin(
                tr("Message Logger"),
                tr("Logs deleted and edited messages, wherever they were, in a log you can search."),
                logger,
                Pref::MessageLogger(!logger),
                Some(Extra::MessageLogger),
            ),
            self.plugin(
                tr("Anti Antilog"),
                tr("With Message Logger: a message edited to hide what it said just before it's deleted, or emptied to a dot, is logged with what it said before, marked Hidden by an edit."),
                prefs.anti_antilog.unwrap_or(false),
                Pref::AntiAntilog(!prefs.anti_antilog.unwrap_or(false)),
                None,
            ),
            self.plugin(
                tr("Split Long Messages"),
                tr("Sends a message longer than Discord allows (2,000 characters, 4,000 with Nitro) as several, cut at line ends and spaces, keeping code blocks whole."),
                split_long,
                Pref::SplitLongMessages(!split_long),
                None,
            ),
            self.plugin(
                tr("Word Suggestions"),
                tr("As a phone's keyboard does, shows up to three words over the message box, under the preview, that finish the word you're typing or come next; a click puts one in. They're learned on this computer from your own messages; nothing is sent anywhere."),
                crate::predict::on(prefs),
                Pref::WordSuggestions(!crate::predict::on(prefs)),
                None,
            ),
            self.plugin(
                tr("Send Queue"),
                tr("When Discord asks to slow down, a message waits as long as Discord asks and goes again by itself, in order, instead of failing. During a slowmode, Enter queues the message and it goes when the slowmode ends. The message box shows how many are waiting; each can be cancelled under it."),
                send_queue,
                Pref::SendQueue(!send_queue),
                None,
            ),
            self.plugin(
                tr("Original Images"),
                tr("The image viewer shows pictures as they were sent, at full quality, instead of the smaller copy Discord makes. Large pictures take longer to open."),
                original_images,
                Pref::OriginalImages(!original_images),
                None,
            ),
            self.plugin(
                tr("Reverse Image Search"),
                tr("A picture's menu gets Search Image, which looks it up with Google Lens, Bing, Yandex or TinEye in your browser."),
                reverse_image_search,
                Pref::ReverseImageSearch(!reverse_image_search),
                None,
            ),
            self.plugin(
                tr("Save All Attachments"),
                tr("A message with several files gets Save All Attachments in its menu: pick a folder and they're all saved there, each with its own name."),
                save_all_attachments,
                Pref::SaveAllAttachments(!save_all_attachments),
                None,
            ),
            self.plugin(
                tr("ZIP Preview"),
                tr("A ZIP's card gets the arrow text files have: it lists the files inside with their sizes, without unpacking anything. Up to 64 MB."),
                zip_preview,
                Pref::ZipPreview(!zip_preview),
                None,
            ),
            self.plugin(
                tr("Picture in Picture"),
                tr("A video playing in a message gets a button in its controls that moves it to a small window floating above other apps, which keeps playing while BACKCORD is minimized. Click it to pause; Return to BACKCORD puts it back."),
                picture_in_picture,
                Pref::PictureInPicture(!picture_in_picture),
                None,
            ),
            self.plugin(
                tr("Link Check"),
                tr("A message with links gets Check Links in its menu: each link is followed redirect by redirect without opening it, showing where it really ends, whether it's encrypted with a valid certificate, lookalike domains, and whether the AntiScam list names it."),
                link_check,
                Pref::LinkCheck(!link_check),
                None,
            ),
            self.plugin(
                tr("PDF Preview"),
                tr("A PDF's card gets the arrow text files have: it shows the first three pages, drawn on this computer. Up to 32 MB; encrypted PDFs aren't shown."),
                pdf_preview,
                Pref::PdfPreview(!pdf_preview),
                None,
            ),
            self.plugin(
                tr("Auto ZIP"),
                tr("Files of the types you list are sent packed in a ZIP, as name.zip. Discord can't block or scan what's inside, and people open it with any archive manager."),
                auto_zip,
                Pref::AutoZip(!auto_zip),
                Some(Extra::AutoZip),
            ),
            self.plugin(
                tr("Compress Large Files"),
                tr("A picture or a video larger than the channel takes is made smaller until it fits, before it waits to go: a picture as a JPEG, a video encoded again as an MP4 at the quality its length allows. What still doesn't fit is split, with Split Large Files on."),
                shrink_files,
                Pref::ShrinkFiles(!shrink_files),
                None,
            ),
            self.plugin(
                tr("Split Large Files"),
                tr("A file larger than the channel takes is cut in parts that fit (name.001, name.002…), up to 10, sent in one message. 7-Zip opens the first part and joins them; on Windows, copy /b also does."),
                split_files,
                Pref::SplitFiles(!split_files),
                None,
            ),
            self.plugin(
                tr("Local Decoration"),
                tr("Wear any avatar decoration from the Shop for free, seen only by you in BACKCORD: open a decoration in the Shop and choose Wear Locally. Others still see your real one."),
                local_decoration,
                Pref::LocalDecoration(!local_decoration),
                None,
            ),
            self.plugin(
                tr("Role Colors Everywhere"),
                tr("Mentions of people in messages, and names in voice channels and on call tiles, take the colour of their highest role, as their names in chat do."),
                role_colors,
                Pref::RoleColorsEverywhere(!role_colors),
                None,
            ),
            self.plugin(
                tr("Account Windows"),
                tr("Switch Accounts shows a + beside each saved account that opens it in a window of its own, beside this one, each with its own account at the same time."),
                account_windows,
                Pref::AccountWindows(!account_windows),
                None,
            ),
            self.plugin(
                tr("Quote as Image"),
                tr("A message's menu offers Quote as Image: a picture of it, with the avatar, the name and the text, ready to send in the composer."),
                quote_image,
                Pref::QuoteImage(!quote_image),
                None,
            ),
            self.plugin(
                tr("Timed Messages"),
                tr("A clock beside the composer: while it's lit, each message you send is deleted after the time you choose, even with BACKCORD closed meanwhile (it goes when it next connects)."),
                timed,
                Pref::TimedMessages(!timed),
                Some(Extra::TimedMessages),
            ),
        ]
        .into_iter()
        .chain(
            super::composing::cards(prefs)
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::compose_plus::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::sendguard_settings::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::chat_extras_page::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::quick_tools::cards(prefs)
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::chatwin_page::cards(prefs)
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::profile_plugins::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::people_plus::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::localedit::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::server_plugins::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain([
            self.plugin(
                tr("Reveal Links"),
                tr("A masked link, whose text hides its address, shows the site it really goes to beside it, so a link that says one site and opens another shows."),
                reveal_links,
                Pref::RevealLinks(!reveal_links),
                None,
            ),
            self.plugin(
                tr("Show Me Your Name"),
                tr("Beside the name on each message, the person's other names in brackets: their username, their display name or both, as you choose, when they aren't the name shown already."),
                show_names,
                Pref::ShowMeYourName(!show_names),
                Some(Extra::ShowMeYourName),
            ),
            self.plugin(
                tr("Show Roles in Chat"),
                tr("Beside the name on each message in a server, the author's highest role, in its colour."),
                roles_in_chat,
                Pref::RolesInChat(!roles_in_chat),
                None,
            ),
            self.plugin(
                tr("Staff Tags"),
                tr("Marks a server's staff by their name on messages, in the member list, on profiles and in voice channels: the owner's crown, ADMIN for administrators and MOD for those who may delete messages, kick, ban or time out."),
                staff_tags,
                Pref::StaffTags(!staff_tags),
                Some(Extra::StaffTags),
            ),
            self.plugin(
                tr("Long Messages as Files"),
                tr("A message you type past Discord's limit goes as message.txt instead of being refused, as a long paste already does."),
                long_as_file,
                Pref::LongAsFile(!long_as_file),
                None,
            ),
            self.plugin(
                tr("Stream Peek"),
                tr("Hovering someone streaming in a voice channel's list shows their stream's preview, without joining the call."),
                stream_peek,
                Pref::StreamPeek(!stream_peek),
                None,
            ),
            self.plugin(
                tr("Voice Narrator"),
                tr("A voice says aloud who joins and who leaves the voice channel you're in: Loquendo's Roberto when Windows has it, else Windows' own."),
                voice_narrator,
                Pref::VoiceNarrator(!voice_narrator),
                None,
            ),
            self.plugin(
                tr("Voice Stats"),
                tr("Counts how long you spend in voice, by channel and by day, and with each person, only on this PC. Its panel shows today, the last 7 days, the total, your top channels and the people you spend the most time with."),
                voice_stats,
                Pref::VoiceStats(!voice_stats),
                Some(Extra::VoiceStats),
            ),
            self.plugin(
                tr("Call Timer"),
                tr("Shows how long you've been in the call beside its dock's status, and beside each person in a voice channel how long they've been in it, since BACKCORD saw them join."),
                call_timer,
                Pref::CallTimer(!call_timer),
                None,
            ),
            self.plugin(
                tr("Voice Channel Search"),
                tr("Type ! in the quick switcher (Ctrl+K) to list the voice channels of all your servers, those with people first, with who's in each and Join. The search also finds a channel by the people in it."),
                voice_search,
                Pref::VoiceChannelSearch(!voice_search),
                None,
            ),
            self.plugin(
                tr("Friends in Voice"),
                tr("The Friends list gets an In Voice button: it lists your friends in voice channels, with the channel and server, and a click joins them."),
                friends_in_voice,
                Pref::FriendsInVoice(!friends_in_voice),
                None,
            ),
            self.plugin(
                tr("VC Panel Settings"),
                tr("While you're in a call, its dock shows your input and output volumes as sliders, and the devices in use, which open the device menus to choose another, without opening Settings."),
                vc_panel,
                Pref::VcPanelSettings(!vc_panel),
                None,
            ),
            self.plugin(
                tr("External Upload"),
                tr("The + in the composer offers Upload to the host you choose: the file goes there and its link goes in your message. Catbox keeps files up to 200 MB; Litterbox takes up to 1 GB and deletes them after the time chosen. No account needed; anyone with the link can download it."),
                file_hosts,
                Pref::FileHosts(!file_hosts),
                Some(Extra::FileHost),
            ),
            self.plugin(
                tr("Silent Typing"),
                tr("Hide that you are typing."),
                silent,
                Pref::ShareTyping(silent),
                Some(Extra::SilentTyping),
            ),
            self.plugin(
                tr("View Icons"),
                tr("Makes avatars and banners in user profiles clickable, and adds View Avatar and View Icon to the menus of people and servers."),
                icons,
                Pref::ViewIcons(!icons),
                Some(Extra::ViewIcons),
            ),
            self.plugin(
                tr("Stream Proof"),
                tr("Hides messages on your screen while you stream, until you show one. Turn it on and off with its button."),
                proof,
                Pref::StreamProof(!proof),
                Some(Extra::StreamProof),
            ),
            self.plugin(
                tr("Message Link Previews"),
                tr("Shows the Discord messages a message links to in a card under it: who wrote them, where, and what they say. Click one to go there."),
                message_links,
                Pref::MessageLinkPreviews(!message_links),
                None,
            ),
            self.plugin(
                tr("Play videos in messages"),
                tr("YouTube, TikTok and Instagram videos play inside their message, with the site's own player, as in Discord's app. Off, they open in the browser."),
                web_videos,
                Pref::WebVideos(!web_videos),
                None,
            ),
            self.plugin(
                tr("Relationship Notifier"),
                tr("Tells you when a friend removes you, a friend request ends, or you're removed from a group DM or a server, and lists it in the inbox's Friend Alerts."),
                relationships,
                Pref::RelationshipNotifier(!relationships),
                Some(Extra::RelationshipNotifier),
            ),
            self.plugin(
                tr("Fake Nitro"),
                tr("Lets you pick any server's emoji and stickers without Nitro: those you can't use are sent as links to their pictures, and such links you receive show as emoji."),
                fake_nitro,
                Pref::FakeNitro(!fake_nitro),
                Some(Extra::FakeNitro),
            ),
            self.plugin(
                tr("LarpCord"),
                tr("One panel, from the pencil by the Inbox, for how your own account shows on this computer: name, avatar, banner, bio, colours, badges, connections, email and phone, for each account. A person's menu imports their profile. Nothing is sent to Discord; Stream Proof shows the real profile but for the email and phone."),
                larpcord,
                Pref::LarpCord(!larpcord),
                Some(Extra::LarpCord),
            ),
            self.plugin(
                tr("Context Larp"),
                tr("Adds joke roleplay actions to the menus of people and messages: Kill, Crucify, Skin Alive, Doxx, Rape, Impregnate, Fuck, Inform Israel and Exterminate. Each only shows a made-up notice here, as if it happened; nothing is sent to anyone."),
                context_larp,
                Pref::ContextLarp(!context_larp),
                None,
            ),
            self.plugin(
                tr("Badge Spoofer"),
                tr("Shows the Discord badges you choose on your own profile, as if you had them. Only you see them, in BACKCORD on this computer: nothing is sent to Discord."),
                badge_spoofer,
                Pref::BadgeSpoofer(!badge_spoofer),
                Some(Extra::BadgeSpoofer),
            ),
            self.plugin(
                tr("Screen Share Alert"),
                tr("A notification tells you when someone in your call starts sharing their screen."),
                share_alert,
                Pref::ScreenShareAlert(!share_alert),
                None,
            ),
            self.plugin(
                tr("Free Voice Activity"),
                tr("Voice channels that require push to talk let you use voice activity anyway: Discord's own client is what holds you to it."),
                free_voice_activity,
                Pref::FreeVoiceActivity(!free_voice_activity),
                None,
            ),
            self.plugin(
                tr("Bulk Actions"),
                tr("Close every DM, ignore every friend request, or leave many servers at once. Discord gets them one a second, so it doesn't refuse them for coming too fast."),
                bulk_actions,
                Pref::BulkActions(!bulk_actions),
                Some(Extra::BulkActions),
            ),
            self.plugin(
                tr("Soundboard Everywhere"),
                tr("Every server's soundboard sounds show in any call, even without Nitro or Use Soundboard. Those Discord wouldn't play for you, or refuses, go through your microphone, as SoundPad does, even while you're muted."),
                soundboard_everywhere,
                Pref::SoundboardEverywhere(!soundboard_everywhere),
                None,
            ),
            self.plugin(
                tr("Local Nicknames"),
                tr("Adds Local nickname to people's menus: a name of your choice shown in place of theirs everywhere in BACKCORD, only to you. Discord isn't told."),
                local_nicknames,
                Pref::LocalNicknames(!local_nicknames),
                None,
            ),
            self.plugin(
                tr("Mark user"),
                tr("Adds Mark user to people's menus: the marked show in bright red in voice, and keep the name they had when marked, their local nickname included, even if they change it. Only you see it."),
                mark_users,
                Pref::MarkUsers(!mark_users),
                None,
            ),
            self.plugin(
                tr("Name History"),
                tr("Keeps the names and usernames BACKCORD sees people go by, from when it's turned on, and adds Name history to their menus."),
                name_history,
                Pref::NameHistory(!name_history),
                None,
            ),
            self.plugin(
                tr("Fake Typing"),
                tr("While it's on, you show as typing in the Discord channel or DM you have open, for as long as you leave it on."),
                fake_typing,
                Pref::FakeTyping(!fake_typing),
                None,
            ),
            self.plugin(
                tr("Hidden Flags"),
                tr("Adds Account Flags to profiles: every flag Discord sends for the account, also those its client doesn't show, such as Likely spammer or Provisional account."),
                hidden_flags,
                Pref::HiddenFlags(!hidden_flags),
                None,
            ),
            self.plugin(
                tr("New Channel Alerts"),
                tr("Notifies you when a channel appears in one of your servers, text or voice; a click opens it."),
                new_channel_alerts,
                Pref::NewChannelAlerts(!new_channel_alerts),
                None,
            ),
            self.plugin(
                tr("Video Download"),
                tr("Adds Download Video to a link's menu in messages: YouTube, TikTok, Instagram, X and the many sites yt-dlp knows, saved in Downloads. Needs yt-dlp.exe beside BACKCORD.exe or on the PATH."),
                video_download,
                Pref::VideoDownload(!video_download),
                None,
            ),
            self.plugin(
                tr("Voice Watch"),
                tr("Shows who is live or on camera right now in all your servers, and keeps a log of who joins, leaves or moves between voice channels and turns their mute, deafen, stream or camera on or off, with when. Kept while BACKCORD runs."),
                voice_watch,
                Pref::VoiceWatch(!voice_watch),
                Some(Extra::VoiceWatch),
            ),
            self.plugin(
                tr("Copy Anything"),
                tr("Adds Copy Name, Copy Username, Copy Status, Copy Mention, Copy Status Link and Copy Profile Colors to people's menus, for text Discord doesn't let you select. Bios copy with a right click on them."),
                copy_anything,
                Pref::CopyAnything(!copy_anything),
                None,
            ),
            self.plugin(
                tr("Unlock Embeds"),
                tr("Pictures and videos linked where Discord shows no preview, such as servers that don't allow embeds, show anyway. BACKCORD fetches them from the site itself, which sees your IP address. Messages already loaded change once they load again."),
                unlock_embeds,
                Pref::UnlockEmbeds(!unlock_embeds),
                None,
            ),
            self.plugin(
                tr("Virtual Camera"),
                tr("Sends a picture or an animated GIF of your choice in place of your camera, in calls and Go Live. Pick it in the plug-in's settings; it takes over from the next time your camera turns on."),
                virtual_camera,
                Pref::VirtualCamera(!virtual_camera),
                Some(Extra::VirtualCamera),
            ),
            self.plugin(
                tr("Silent Calls"),
                tr("Starting a call in a DM or a group doesn't ring anyone: they see the call and join when they like."),
                silent_calls,
                Pref::SilentCalls(!silent_calls),
                None,
            ),
            self.plugin(
                tr("Stream Bitrate"),
                tr("Lets your screen share use up to the bit rate you choose, from 2 to 20 Mbit/s. Your connection still sets the limit."),
                stream_bitrate,
                Pref::StreamBitrateOn(!stream_bitrate),
                Some(Extra::StreamBitrate),
            ),
            self.plugin(
                tr("Custom Stream Preview"),
                tr("The preview others see of your stream is a picture you choose, not your screen."),
                stream_preview,
                Pref::StreamPreviewOn(!stream_preview),
                Some(Extra::StreamPreview),
            ),
            self.plugin(
                tr("SoundPad"),
                tr("Plays sound files of yours into the call through your microphone, from this feature's settings."),
                soundpad,
                Pref::SoundPad(!soundpad),
                Some(Extra::SoundPad),
            ),
            self.plugin(
                tr("Status Cycler"),
                tr("Your custom status changes to the next of the statuses you list, every few minutes, round and round."),
                status_cycler,
                Pref::StatusCycler(!status_cycler),
                Some(Extra::StatusCycler),
            ),
            self.plugin(
                tr("Typing Friends"),
                tr("The Friends list shows who's typing to you in your DM, in place of their status."),
                typing_friends,
                Pref::TypingFriends(!typing_friends),
                None,
            ),
            self.plugin(
                tr("Hide Servers"),
                tr("Adds Hide Server to a server's menu: it leaves the server list and the quick switcher. Its settings list them to show them again, and can keep them in a Hidden servers folder at the end of the list."),
                hide_servers,
                Pref::HideServers(!hide_servers),
                Some(Extra::HideServers),
            ),
            self.plugin(
                tr("Server Pinner"),
                tr("Adds Pin to Top to a server's menu: pinned servers stay at the top of the server list, under the DMs, in the order you pinned them, out of their folders. Only on this PC: Discord's order doesn't change."),
                server_pinner,
                Pref::ServerPinner(!server_pinner),
                Some(Extra::ServerPinner),
            ),
            self.plugin(
                tr("Unread Count Badge"),
                tr("Shows how many messages are unread beside each channel, not only mentions. Discord doesn't say how many, so BACKCORD counts those that come while it's open: a channel already unread before shows the count with a +."),
                unread_counts,
                Pref::UnreadCountBadge(!unread_counts),
                Some(Extra::UnreadCountBadge),
            ),
            self.plugin(
                tr("Message Peek"),
                tr("Shows each DM's latest message under its name in the DM list, with its time; yours start with You. The latest DMs' are loaded once, one message each; the others show as messages come."),
                message_peek,
                Pref::MessagePeek(!message_peek),
                None,
            ),
            self.plugin(
                tr("User Voice Show"),
                tr("Shows a speaker beside people in the member list who are in a voice channel you can see. Point at it for the channel and its server; click it to go there."),
                user_voice_show,
                Pref::UserVoiceShow(!user_voice_show),
                None,
            ),
            self.plugin(
                tr("Mute All Servers"),
                tr("Adds Mute All Servers and Unmute All Servers to a server's menu: every server is muted and marked as read, or unmuted again, in one click. Each server can still be changed from its own menu."),
                mute_all_servers,
                Pref::MuteAllServers(!mute_all_servers),
                None,
            ),
            self.plugin(
                tr("New User Indicator"),
                tr("Marks accounts created in the last two weeks with NEW beside their name in chat; point at it for how many days old the account is."),
                new_user_indicator,
                Pref::NewUserIndicator(!new_user_indicator),
                None,
            ),
            self.plugin(
                tr("Block Keywords"),
                tr(BLOCK_KEYWORDS_ABOUT),
                block_keywords,
                Pref::BlockKeywords(!block_keywords),
                Some(Extra::BlockKeywords),
            ),
            self.plugin(
                tr("Server Info"),
                tr("Adds Server Info to a server's menu: when it was made, its owner, how many members, channels, categories and roles it has, and whether it's verified or a Community. Click a line to copy it."),
                server_info,
                Pref::ServerInfo(!server_info),
                None,
            ),
            self.plugin(
                tr("Embedded URLs"),
                tr("Links you send to X, Twitter, Bluesky and Reddit posts go as fixupx, fxtwitter, fxbsky and rxddit links, which show the post, its pictures and videos embedded in Discord."),
                embedded_urls,
                Pref::EmbeddedUrls(!embedded_urls),
                None,
            ),
            self.plugin(
                tr("Instant Screenshare"),
                tr("Starts sharing your screen as soon as you join a voice channel, at your stream quality: what you shared last in this run, else your whole screen. Not in DM calls."),
                instant_screenshare,
                Pref::InstantScreenshare(!instant_screenshare),
                None,
            ),
            self.plugin(
                tr("Custom User Colors"),
                tr(USER_COLORS_ABOUT),
                custom_user_colors,
                Pref::CustomUserColors(!custom_user_colors),
                Some(Extra::CustomUserColors),
            ),
            self.plugin(
                tr("Timezones"),
                tr(TIMEZONES_ABOUT),
                timezones,
                Pref::Timezones(!timezones),
                Some(Extra::Timezones),
            ),
            self.plugin(
                tr("Status Presets"),
                tr("Adds Saved Statuses to the custom status dialog: keep the status you wrote with Save as preset, then set any kept one again with a click."),
                status_presets_on,
                Pref::StatusPresets(!status_presets_on),
                None,
            ),
            self.plugin(
                tr("Collapsible UI"),
                tr(COLLAPSIBLE_ABOUT),
                collapsible_ui,
                Pref::CollapsibleUi(!collapsible_ui),
                Some(Extra::CollapsibleUi),
            ),
            self.plugin(
                tr("Profile Sets"),
                tr("Adds Profile Presets to the profile editor: keep its name, pronouns, bio and colours with Save as preset, then load any kept one into the editor with a click and save it. Pictures aren't kept."),
                profile_sets,
                Pref::ProfileSets(!profile_sets),
                None,
            ),
            self.plugin(
                tr("Modes"),
                tr("Adds Modes to your account's popover: Save Current as Mode keeps your status, custom status and Focus Mode together, and a click on a mode sets them all again."),
                modes_on,
                Pref::Modes(!modes_on),
                None,
            ),
            self.plugin(
                tr("Favorite Media"),
                tr("Puts the favourites star on every picture and video in chat, not only GIFs: they join your favourite GIFs, in the GIF picker's Favorites. Discord's links to attachments can stop working after a while."),
                favorite_media,
                Pref::FavoriteMedia(!favorite_media),
                None,
            ),
            self.plugin(
                tr("GIF Collections"),
                tr("Sorts your favourite GIFs into collections: in the GIF picker's Favorites, + New makes one named as the search box reads, and the + on a GIF puts it in the collection last chosen; − takes it out."),
                gif_collections_on,
                Pref::GifCollections(!gif_collections_on),
                None,
            ),
            self.plugin(
                tr("GIF Transfer"),
                tr(GIF_TRANSFER_ABOUT),
                gif_transfer,
                Pref::GifTransfer(!gif_transfer),
                Some(Extra::GifTransfer),
            ),
            self.plugin(
                tr("Office Preview"),
                tr("Word, Excel, PowerPoint and OpenDocument files get the arrow text files have: their card shows the words inside (paragraphs, cells, slides), read on this computer without running anything. Up to 16 MB."),
                office_preview,
                Pref::OfficePreview(!office_preview),
                None,
            ),
            self.plugin(
                tr("Copy File Contents"),
                tr("A text file's preview gets a Copy button that puts what it shows on the clipboard."),
                copy_file_contents,
                Pref::CopyFileContents(!copy_file_contents),
                None,
            ),
            self.plugin(
                tr("Voice Download"),
                tr("Voice messages get a Save button beside their speed, to keep the recording as a file."),
                voice_download,
                Pref::VoiceDownload(!voice_download),
                None,
            ),
            self.plugin(
                tr("Fix File Extensions"),
                tr("Files you send with an extension Discord doesn't preview go named with the usual one for the same format: .jfif as .jpg, .apng as .png, .m4v as .mp4, .oga as .ogg."),
                fix_file_extensions,
                Pref::FixFileExtensions(!fix_file_extensions),
                None,
            ),
            self.plugin(
                tr("Image Filename"),
                tr("Shows a picture's or video's file name when the pointer rests on it; a GIF from Tenor, Giphy or Klipy shows the name in its link instead of just GIF."),
                image_filename,
                Pref::ImageFilename(!image_filename),
                None,
            ),
            self.plugin(
                tr("No Mosaic"),
                tr("A message's pictures show one under the other, each whole at its own size, instead of cut into Discord's mosaic."),
                no_mosaic,
                Pref::NoMosaic(!no_mosaic),
                None,
            ),
            self.plugin(
                tr("Hide Media"),
                tr("Adds Hide Media to a message's menu: its pictures, videos, files, stickers and link previews fold away, here only, until Show Media brings them back."),
                hide_media,
                Pref::HideMedia(!hide_media),
                None,
            ),
            self.plugin(
                tr("Sticker Blocker"),
                tr(STICKER_BLOCKER_ABOUT),
                sticker_blocker,
                Pref::StickerBlocker(!sticker_blocker),
                Some(Extra::StickerBlocker),
            ),
            self.plugin(
                tr("Trigger Warning"),
                tr(TRIGGER_WARNING_ABOUT),
                trigger_warning,
                Pref::TriggerWarning(!trigger_warning),
                Some(Extra::TriggerWarning),
            ),
            self.plugin(
                tr("Open in App"),
                tr("Spotify and Steam links you click open in the Spotify and Steam apps rather than the browser, when they're installed."),
                open_in_app,
                Pref::OpenInApp(!open_in_app),
                None,
            ),
            self.plugin(
                tr("Blur NSFW"),
                tr("Covers every picture and video in age-restricted (NSFW) channels, as a spoiler is: a click shows it."),
                blur_nsfw,
                Pref::BlurNsfw(!blur_nsfw),
                None,
            ),
            self.plugin(
                tr("Fast PFP"),
                tr("Adds Set as Avatar and Set as Banner to a picture's menu in chat: the profile editor opens with it, to save there."),
                fast_pfp,
                Pref::FastPfp(!fast_pfp),
                None,
            ),
            self.plugin(
                tr("Client Side Block"),
                tr(CLIENT_BLOCK_ABOUT),
                client_block,
                Pref::ClientBlock(!client_block),
                Some(Extra::ClientBlock),
            ),
            self.plugin(
                tr("Floating Notes"),
                tr("Adds a pencil to the chat's header: it opens a notepad over the chat with your notes for that channel or DM, kept only on this PC."),
                floating_notes,
                Pref::FloatingNotes(!floating_notes),
                None,
            ),
            self.plugin(
                tr("Auto Translate"),
                tr("Adds Auto Translate to a channel's or DM's menu: there, the newest messages of others are translated as they come, with the translation service chosen in Settings → Language; those already in your language are left alone."),
                auto_translate,
                Pref::AutoTranslate(!auto_translate),
                Some(Extra::AutoTranslate),
            ),
            self.plugin(
                tr("Channel Gallery"),
                tr("Adds Gallery to a channel's or DM's menu: its pictures and videos in a grid, the newest first, from the messages loaded; a click shows one large."),
                channel_gallery,
                Pref::ChannelGallery(!channel_gallery),
                None,
            ),
            self.plugin(
                tr("No Edited Timestamp"),
                tr("Hides the (edited) mark under every edited message."),
                TcSwitch::NoEdited.on(prefs),
                Pref::Tc(TcSwitch::NoEdited, !TcSwitch::NoEdited.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Pin Icon"),
                tr("Puts a pin under the messages pinned in their channel."),
                TcSwitch::PinIcon.on(prefs),
                Pref::Tc(TcSwitch::PinIcon, !TcSwitch::PinIcon.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Word Count"),
                tr("Shows how many words a message has, small, under it."),
                TcSwitch::WordCount.on(prefs),
                Pref::Tc(TcSwitch::WordCount, !TcSwitch::WordCount.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Reply Timestamp"),
                tr("Shows when the message a reply answers was sent, on the line that quotes it."),
                TcSwitch::ReplyTimestamp.on(prefs),
                Pref::Tc(TcSwitch::ReplyTimestamp, !TcSwitch::ReplyTimestamp.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Tone Indicators"),
                tr("Under a message with tone indicators such as /srs or /j, says what each means."),
                TcSwitch::ToneIndicators.on(prefs),
                Pref::Tc(TcSwitch::ToneIndicators, !TcSwitch::ToneIndicators.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Rich Magnet Links"),
                tr("Shows each magnet link in a message as a card with its name and size, to copy or open."),
                TcSwitch::MagnetCards.on(prefs),
                Pref::Tc(TcSwitch::MagnetCards, !TcSwitch::MagnetCards.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Song Link"),
                tr("Under Spotify, Apple Music, YouTube Music, Deezer, Tidal and SoundCloud links, a button that opens the song on song.link, for every other streaming service."),
                TcSwitch::SongLink.on(prefs),
                Pref::Tc(TcSwitch::SongLink, !TcSwitch::SongLink.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Sort Reactions"),
                tr("Shows a message's reactions with the most used first."),
                TcSwitch::SortReactions.on(prefs),
                Pref::Tc(TcSwitch::SortReactions, !TcSwitch::SortReactions.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Custom Quick Reactions"),
                tr("The hover bar and a message's menu offer the reactions you choose, more than three, instead of your most used."),
                TcSwitch::QuickReactions.on(prefs),
                Pref::Tc(TcSwitch::QuickReactions, !TcSwitch::QuickReactions.on(prefs)),
                Some(Extra::QuickReactions),
            ),
            self.plugin(
                tr("Show All Message Buttons"),
                tr("A message's hover bar always shows Pin, Create Thread and Reply too, without holding Shift."),
                TcSwitch::AllMessageButtons.on(prefs),
                Pref::Tc(TcSwitch::AllMessageButtons, !TcSwitch::AllMessageButtons.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Quick Mention"),
                tr("Adds a button to a message's hover bar that mentions its author in the composer."),
                TcSwitch::QuickMention.on(prefs),
                Pref::Tc(TcSwitch::QuickMention, !TcSwitch::QuickMention.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Export Message"),
                tr("Adds Export Message to a message's menu: its text, author, time and attachments' links saved to a file in Downloads."),
                TcSwitch::ExportMessage.on(prefs),
                Pref::Tc(TcSwitch::ExportMessage, !TcSwitch::ExportMessage.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Silent Edit"),
                tr("Adds Silent Edit to your own messages' menu: the new text is sent as a new message that notifies nobody, answering what the old one answered, and the old one is deleted, so no \"(edited)\" shows. Messages with files keep the plain edit."),
                TcSwitch::SilentEdit.on(prefs),
                Pref::Tc(TcSwitch::SilentEdit, !TcSwitch::SilentEdit.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Find Reply"),
                tr("Adds Find Reply to a message's menu: it jumps to the first reply to it among the messages loaded."),
                TcSwitch::FindReply.on(prefs),
                Pref::Tc(TcSwitch::FindReply, !TcSwitch::FindReply.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Hide Messages"),
                tr("Adds Hide Message to a message's menu: it leaves the chat here only, until BACKCORD closes or this is turned off."),
                TcSwitch::HideMessages.on(prefs),
                Pref::Tc(TcSwitch::HideMessages, !TcSwitch::HideMessages.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Last Active"),
                tr("Adds Author's Last Message to a message's menu: it jumps to the newest loaded message of the same person."),
                TcSwitch::LastActive.on(prefs),
                Pref::Tc(TcSwitch::LastActive, !TcSwitch::LastActive.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Content Warning"),
                tr("Covers the messages that say one of the words you choose with a blur: a click shows them."),
                TcSwitch::ContentWarning.on(prefs),
                Pref::Tc(TcSwitch::ContentWarning, !TcSwitch::ContentWarning.on(prefs)),
                Some(Extra::ContentWarning),
            ),
            self.plugin(
                tr("URL Highlighter"),
                tr("Highlights the links whose address has one of the words you choose."),
                TcSwitch::UrlHighlighter.on(prefs),
                Pref::Tc(TcSwitch::UrlHighlighter, !TcSwitch::UrlHighlighter.on(prefs)),
                Some(Extra::UrlHighlighter),
            ),
            self.plugin(
                tr("Unindent"),
                tr("Takes off the indent all the lines of a code block share, so pasted code starts at the edge."),
                TcSwitch::Unindent.on(prefs),
                Pref::Tc(TcSwitch::Unindent, !TcSwitch::Unindent.on(prefs)),
                None,
            ),
            self.plugin(
                tr("More Jumbo Emoji"),
                tr("A message of nothing but emoji shows them large up to 200 rather than Discord's 30."),
                TcSwitch::MoreJumbo.on(prefs),
                Pref::Tc(TcSwitch::MoreJumbo, !TcSwitch::MoreJumbo.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Message Colors"),
                tr("Puts a square of the colour after each #rrggbb colour code written in a message."),
                TcSwitch::MessageColors.on(prefs),
                Pref::Tc(TcSwitch::MessageColors, !TcSwitch::MessageColors.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Don't Round My Timestamps"),
                tr("Relative times in messages count whole units, rounded down: 7.6 years read as 7 years, not 8."),
                TcSwitch::FloorRelative.on(prefs),
                Pref::Tc(TcSwitch::FloorRelative, !TcSwitch::FloorRelative.on(prefs)),
                None,
            ),
            self.plugin(
                tr("ImageLink"),
                tr("A message of nothing but a picture's link keeps the link over the picture, rather than leaving it out as Discord does. For messages that come from now on."),
                TcSwitch::ImageLink.on(prefs),
                Pref::Tc(TcSwitch::ImageLink, !TcSwitch::ImageLink.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Whitelisted Emojis"),
                tr(WHITELIST_ABOUT),
                TcSwitch::WhitelistedEmojis.on(prefs),
                Pref::Tc(
                    TcSwitch::WhitelistedEmojis,
                    !TcSwitch::WhitelistedEmojis.on(prefs),
                ),
                Some(Extra::WhitelistedEmojis),
            ),
            self.plugin(
                tr("Force Mono"),
                tr("Your Discord calls play the same sound in both ears, for one earbud or a mono speaker: voices panned or in stereo are folded to the middle."),
                force_mono,
                Pref::ForceMono(!force_mono),
                None,
            ),
            self.plugin(
                tr("Solo Audio"),
                tr(SOLO_AUDIO_ABOUT),
                solo_audio,
                Pref::SoloAudio(!solo_audio),
                Some(Extra::SoloAudio),
            ),
            self.plugin(
                tr("Universal Volume"),
                tr(UNIVERSAL_VOLUME_ABOUT),
                universal_volume,
                Pref::UniversalVolume(!universal_volume),
                Some(Extra::UniversalVolume),
            ),
            self.plugin(
                tr("Keep Awake in Calls"),
                tr(super::sysplus_system::KEEP_AWAKE_ABOUT),
                prefs.sysplus_keep_awake.unwrap_or(true),
                Pref::SysplusKeepAwake(!prefs.sysplus_keep_awake.unwrap_or(true)),
                Some(Extra::SysplusKeepAwake),
            ),
            self.plugin(
                tr("Stereo Guard"),
                tr("Silences, only for you, anyone in your Discord calls whose sound comes in stereo, panned or widened, as earrape and soundboard tricks often do, for 3 seconds after the last such sound."),
                stereo_guard,
                Pref::StereoGuard(!stereo_guard),
                None,
            ),
            self.plugin(
                tr("Ignore Calls"),
                tr(IGNORE_CALLS_ABOUT),
                ignore_calls,
                Pref::IgnoreCalls(!ignore_calls),
                Some(Extra::IgnoreCalls),
            ),
            self.plugin(
                tr("Camera Sounds"),
                tr("Plays a sound when someone in your call turns their camera on or off, as when a stream starts or stops."),
                camera_sounds,
                Pref::CameraSounds(!camera_sounds),
                None,
            ),
            self.plugin(
                tr("Fake Mute Detector"),
                tr("Marks, in the call and under the voice channel, anyone BACKCORD hears speaking while they show as muted or deafened: their client still sends their voice."),
                fake_mute_detector,
                Pref::FakeMuteDetector(!fake_mute_detector),
                None,
            ),
            self.plugin(
                tr("Disable Cameras"),
                tr("Others' cameras in calls stay off for you, as Disable Video does, until you choose Enable Video in someone's menu. You don't receive them, which saves bandwidth."),
                disable_cameras,
                Pref::DisableCameras(!disable_cameras),
                None,
            ),
            self.plugin(
                tr("Voice Double Click"),
                tr("A voice channel in the channel list joins only with a double click, so a stray click doesn't put you in a call."),
                voice_double_click,
                Pref::VoiceDoubleClick(!voice_double_click),
                None,
            ),
            self.plugin(
                tr("Full Avatar Tiles"),
                tr("A call's tile without a camera is filled by the person's avatar, with rounded corners, in place of a small circle."),
                full_avatar_tiles,
                Pref::FullAvatarTiles(!full_avatar_tiles),
                None,
            ),
            self.plugin(
                tr("Click to Unmute"),
                tr("Someone you muted for yourself shows a red mark under the voice channel; a click on it unmutes them."),
                click_to_unmute,
                Pref::ClickToUnmute(!click_to_unmute),
                None,
            ),
            self.plugin(
                tr("Voice Buttons"),
                tr("Someone under the pointer in a voice channel's list shows two buttons: Message, which opens your DM with them, and Mute or Unmute, only for you."),
                voice_buttons,
                Pref::VoiceButtons(!voice_buttons),
                None,
            ),
            self.plugin(
                tr("Random Voice"),
                tr("Adds Join a Random Voice Channel to the command palette (Ctrl+Shift+K): it joins one of the open server's voice channels you may join, one with people in it when there is."),
                random_voice,
                Pref::RandomVoice(!random_voice),
                None,
            ),
            self.plugin(
                tr("Mic Test Button"),
                tr("Adds a button to your account card, by Settings, that opens Voice & Video and starts the mic test: you hear your microphone back as others would. A second click stops it."),
                mic_test_button,
                Pref::MicTestButton(!mic_test_button),
                None,
            ),
            self.plugin(
                tr("Record My Mic"),
                tr("Adds Record My Microphone to the command palette (Ctrl+Shift+K): it records your microphone, in or out of calls, until you choose it again, up to 20 minutes, and saves it in Downloads as an .ogg file. Only your own voice is recorded."),
                record_mic,
                Pref::RecordMic(!record_mic),
                None,
            ),
            self.plugin(
                tr("Bigger Stream Preview"),
                tr("The stream's preview that Stream Peek shows over LIVE in the channel list is twice as large: 640 by 360."),
                bigger_stream_preview,
                Pref::BiggerStreamPreview(!bigger_stream_preview),
                None,
            ),
            self.plugin(
                tr("Fun Commands"),
                tr("Adds playful commands to type in a Discord chat, done here before the message goes: /clap, /ington, /native (no capitals or punctuation), /uwu or /nya, /kitten, /reverse, /ship name and name, /vibe, and /whispers, which passes the text through many languages with the translation service chosen in Settings → Language and puts the result back in the composer."),
                fun_commands,
                Pref::FunCommands(!fun_commands),
                None,
            ),
            self.plugin(
                tr("Sent From My Uname"),
                tr("Signs each message you send in Discord with a small line under it: your username and the system you write from."),
                sent_from,
                Pref::SentFromMyUname(!sent_from),
                None,
            ),
            self.plugin(
                tr("Keyboard Sounds"),
                tr("Plays a key's sound as you write in the composer: Classic's soft click, or real mechanical switches (Cherry MX Blue, Brown, Red, Black, Topre, Everglide), each with its own space bar, Enter and Backspace."),
                keyboard_sounds,
                Pref::KeyboardSounds(!keyboard_sounds),
                Some(Extra::KeyboardSounds),
            ),
            self.plugin(
                tr("Moyai"),
                tr("Plays a deep boom when someone's new message in the chat you have open says 🗿."),
                moyai,
                Pref::Moyai(!moyai),
                None,
            ),
            self.plugin(
                tr("Sound Triggers"),
                tr("Plays a chime when someone's new message in the chat you have open says one of the words or emoji you choose."),
                sound_triggers,
                Pref::SoundTriggers(!sound_triggers),
                Some(Extra::SoundTriggers),
            ),
            self.plugin(
                tr("Animalese"),
                tr("Babbles each new message of others in the chat you have open, in Animal Crossing's animalese: a short blip for each letter."),
                animalese,
                Pref::Animalese(!animalese),
                None,
            ),
            self.plugin(
                tr("Husk"),
                tr("Adds a reaction button with one emoji of your choice (💀 unless chosen) to every message's hover bar, to react with it in one click."),
                husk,
                Pref::Husk(!husk),
                Some(Extra::Husk),
            ),
            self.plugin(
                tr("Snowfall"),
                tr("Lets snow fall gently over the window. It doesn't take clicks, and stops while moving pictures are paused."),
                snowfall,
                Pref::Snowfall(!snowfall),
                None,
            ),
            self.plugin(
                tr("Cursor Buddy"),
                tr("A little round friend in your accent colour follows the pointer around the window, a step behind, looking where it goes."),
                cursor_buddy,
                Pref::CursorBuddy(!cursor_buddy),
                None,
            ),
            self.plugin(
                tr("Ghosted"),
                tr("Puts a little ghost on DMs where the other person wrote last and you haven't answered. It uses the DMs' latest messages, as Message Peek does."),
                ghosted,
                Pref::Ghosted(!ghosted),
                None,
            ),
            self.plugin(
                tr("Punishment Commands"),
                tr("Adds Bot Commands to people's menus in a server: Warn, Mute, Kick or Ban writes your moderation bot's command about them in the composer (!ban @them, or the prefix you choose), for you to finish and send."),
                punishment_commands,
                Pref::PunishmentCommands(!punishment_commands),
                Some(Extra::PunishmentCommands),
            ),
            self.plugin(
                tr("Better Ban Reasons"),
                tr("Adds your own reasons to the ban dialog, after Discord's, to pick in one click."),
                better_ban_reasons,
                Pref::BetterBanReasons(!better_ban_reasons),
                Some(Extra::BetterBanReasons),
            ),
            self.plugin(
                tr("Fast Delete Channels"),
                tr("Puts a trash can on a channel's row under the pointer, where you may delete it: a click asks, then deletes it."),
                fast_delete_channels,
                Pref::FastDeleteChannels(!fast_delete_channels),
                None,
            ),
            self.plugin(
                tr("Voice Chat Utilities"),
                tr("Adds Disconnect All, Server Mute All, Server Unmute All and Move All to My Channel to a voice channel's menu, as your permissions allow: each acts on everyone else in it when you click it."),
                voice_chat_utilities,
                Pref::VoiceChatUtilities(!voice_chat_utilities),
                None,
            ),
            self.plugin(
                tr("Staff Scanner"),
                tr("Marks a server's owner, administrators and moderators in its voice channels, and tells you with a notice and a chime when one joins the voice channel you're in."),
                staff_scanner,
                Pref::StaffScanner(!staff_scanner),
                None,
            ),
        ])
        .chain(self.notify_cards())
        .chain(self.tweak_cards())
        .chain(self.ui_tweak_cards())
        .chain(self.risky_cards())
        .chain(self.look_cards())
        .chain(self.text_extras_cards())
        .chain(self.view_extras_cards())
        .chain(self.call_rules_cards())
        .chain(self.guard_extras_cards())
        .chain(self.tool_cards())
        .chain(self.small_tools_cards())
        .chain(self.image_extras_cards())
        .chain(self.compose_extras_cards())
        .chain(self.reply_extras_cards())
        .chain(self.outside_services_cards())
        .chain(self.inspect_tools_cards())
        .chain(self.call_extras_cards())
        .chain(self.sound_extras_cards())
        .chain(self.channel_extras_cards())
        .chain(self.purge_cards())
        .chain(self.automation_extras_cards())
        .chain(self.look_extras_cards())
        .chain(self.system_tools_cards())
        .chain(self.web_extras_cards())
        .chain(self.call_tools_cards())
        .chain(self.fun_extras_cards())
        .chain(self.developer_tools_cards())
        .chain(self.outside_window_cards())
        .chain(self.presence_cards())
        .flatten()
        .collect();
        cards
    }

    pub(in crate::settings) fn extras_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let cards = self.plugin_cards();
        let searching = self.narrowed();
        let search = form::field(
            theme,
            PLUGIN_SEARCH,
            tr("Search plugins"),
            &self.s.plugin_search,
        )
        .on_input(|query| Message::Settings(Event::PluginSearch(query)));
        let total = cards.len();
        let active = cards.iter().filter(|card| card.on).count();
        let mut none_found = true;
        let mut sections: Vec<Vec<Element<'a, Message>>> =
            PluginGroup::ALL.iter().map(|_| Vec::new()).collect();
        let mut starred: Vec<Element<'a, Message>> = Vec::new();
        let mut named: Vec<Element<'a, Message>> = Vec::new();
        for card in cards {
            // A card at home on another page shows there, unless starred
            // or searched for.
            if card.home.is_some() && !card.starred && !searching {
                continue;
            }
            if let Some(element) = card.element {
                none_found = false;
                if card.starred {
                    starred.push(element);
                } else if card.named {
                    named.push(element);
                } else {
                    sections[card.group as usize].push(element);
                }
            }
        }
        let mut grid = column![].spacing(12);
        // Plugin Stars: the starred cards first.
        if !starred.is_empty() {
            grid = grid.push(
                row![
                    self.cx.look.glyph(Icon::StarFilled, 18, theme.muted),
                    text(tr("Starred")).size(19).font(BOLD).color(theme.text),
                    text(starred.len().to_string()).size(14).color(theme.muted),
                ]
                .spacing(8)
                .padding([6, 8])
                .align_y(Alignment::Center),
            );
            grid = grid.extend(self.card_rows(starred));
        }
        grid = grid.extend(self.card_rows(named));
        for (group, section) in PluginGroup::ALL.into_iter().zip(sections) {
            if section.is_empty() {
                continue;
            }
            // A search or a filter opens every section, so what it finds
            // shows.
            let folded = !searching
                && prefs
                    .folded_plugin_groups
                    .iter()
                    .any(|key| key == group.key());
            let chevron = if folded {
                Icon::ChevronRight
            } else {
                Icon::ChevronDown
            };
            let head = row![
                self.cx.look.glyph(chevron, 18, theme.muted),
                text(tr(group.title()))
                    .size(19)
                    .font(BOLD)
                    .color(theme.text),
                text(section.len().to_string()).size(14).color(theme.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            grid = grid.push(
                iced::widget::button(container(head).padding([6, 8]).width(Length::Fill))
                    .padding(0)
                    .width(Length::Fill)
                    .on_press(pref(Pref::FoldPluginGroup(group.key())))
                    .style(backcord_iced_kit::controls::lit_style(
                        None,
                        theme.wash(0.06),
                        6.0,
                    )),
            );
            if folded {
                continue;
            }
            grid = grid.extend(self.card_rows(section));
        }
        let customs = self.found_customs();
        if none_found && customs.is_empty() {
            grid = grid.push(
                text(tr("No plugins found."))
                    .size(14)
                    .color(theme.secondary),
            );
        }
        let mut parts = vec![
            row![
                form::title(theme, tr("Plugins")),
                text(backcord_iced_kit::i18n::t(format!(
                    "{active} on, {total} in all"
                )))
                .size(15)
                .color(theme.secondary),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
            search.into(),
            choices(
                theme,
                &[tr("All"), tr("Turned on"), tr("Turned off")],
                PluginFilter::ALL
                    .iter()
                    .position(|filter| *filter == self.s.plugin_filter)
                    .unwrap_or(0),
                |index| {
                    Message::Settings(Event::PluginFilter(
                        PluginFilter::ALL.get(index).copied().unwrap_or_default(),
                    ))
                },
            ),
            form::note(
                theme,
                tr(
                    "The plugins for themes, calls, notifications and security are on those pages, and the tools on Tools; the search here finds them all.",
                ),
            ),
            grid.into(),
        ];
        // Safe Mode and the culprit finder, above the cards.
        parts.splice(3..3, self.sysplus_safe_row());
        parts.extend(self.custom_plugins(customs));
        form::page(parts)
    }

    /// Whether Plugins shows only some of its cards: those a search finds,
    /// or those on or off.
    fn narrowed(self) -> bool {
        !self.s.plugin_search.trim().is_empty() || self.s.plugin_filter != PluginFilter::All
    }

    /// The custom plug-ins Plugins' search and filter show.
    fn found_customs(self) -> Vec<backcord_core::plugins::Plugin> {
        let mut plugins = backcord_core::plugins::list();
        if self.narrowed() {
            let query = &self.s.plugin_search;
            plugins.retain(|plugin| {
                let manifest = &plugin.manifest;
                self.s.plugin_filter.shows(plugin.enabled)
                    && (plugin_found(query, &manifest.name, &manifest.description)
                        || plugin_found(query, &plugin.id, &manifest.author))
            });
        }
        plugins
    }

    /// Custom Plugins: Load Plugin, the folder, the console, and a card for
    /// each of `plugins`, those loaded that the search finds.
    fn custom_plugins(
        self,
        plugins: Vec<backcord_core::plugins::Plugin>,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let settings = |event| Some(Message::Settings(event));
        // They run in the main window alone (`chatwin::start_plugins`).
        if crate::chatwin::is_child() {
            return vec![
                form::title(theme, tr("Custom Plugins")),
                form::note(
                    theme,
                    tr("Custom plugins are in BACKCORD's main window: turn them on and off there."),
                ),
            ];
        }
        let mut parts: Vec<Element<'a, Message>> = vec![
            form::title(theme, tr("Custom Plugins")),
            form::note(
                theme,
                tr(
                    "Plugins you write or are given, in Luau: a folder with its plugin.toml and main.lua, or a ZIP of it. They start off: turn on only those you trust, after reading what they ask for.",
                ),
            ),
            form::buttons([
                action(
                    theme,
                    tr("Load Plugin…"),
                    Kind::Primary,
                    settings(Event::PickPlugin).filter(|_| self.s.plugin_busy.is_none()),
                )
                .into(),
                action(
                    theme,
                    tr("Open Plugins Folder"),
                    Kind::Plain,
                    settings(Event::PluginFolder),
                )
                .into(),
                action(
                    theme,
                    tr("Console"),
                    Kind::Plain,
                    Some(show(Some(Extra::PluginConsole))),
                )
                .into(),
                action(
                    theme,
                    tr("Look Again"),
                    Kind::Plain,
                    settings(Event::PluginsRescan),
                )
                .into(),
            ]),
        ];
        if let Some(work) = &self.s.plugin_busy {
            let words = match work {
                PluginWork::Installing => tr("Installing the plugin..."),
                PluginWork::Removing(_) => tr("Removing the plugin..."),
            };
            parts.push(text(words).size(14).color(theme.muted).into());
        }
        if let Some(note) = &self.s.plugin_note {
            let (words, colour) = match note {
                Ok(id) => (
                    t(format!("Loaded {id}: turn it on below.")),
                    theme.secondary,
                ),
                Err(error) => (t(error.clone()), theme.danger_text),
            };
            parts.push(text(words).size(14).color(colour).into());
        }
        if plugins.is_empty() && !self.narrowed() {
            parts.push(form::note(
                theme,
                tr("No custom plugins yet. Open Plugins Folder shows where they go."),
            ));
        }
        for plugin in plugins {
            parts.push(self.custom_card(plugin));
        }
        parts
    }

    /// A custom plug-in's card: its name, version and author, its switch,
    /// what it does, asks and offers, why it isn't running, Reload and
    /// Remove.
    fn custom_card(self, plugin: backcord_core::plugins::Plugin) -> Element<'a, Message> {
        use backcord_core::plugins::Permission;
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let t = backcord_iced_kit::i18n::t;
        let manifest = &plugin.manifest;
        let name = if manifest.name.is_empty() {
            plugin.id.clone()
        } else {
            manifest.name.clone()
        };
        let mut byline = Vec::new();
        if !manifest.version.is_empty() {
            byline.push(format!("v{}", manifest.version));
        }
        if !manifest.author.is_empty() {
            byline.push(t(format!("by {}", manifest.author)));
        }
        if plugin.running {
            byline.push(tr("running").to_owned());
        }
        // Started again while its folder goes, it would hold it.
        let going = matches!(
            &self.s.plugin_busy,
            Some(PluginWork::Removing(id)) if *id == plugin.id
        );
        let toggle = form::toggle(
            theme,
            plugin.enabled,
            (!going).then(|| {
                Message::Settings(Event::PluginEnable(plugin.id.clone(), !plugin.enabled))
            }),
        );
        let top = row![
            column![
                text(name).size(16).font(BOLD).color(theme.text),
                text(byline.join(" · ")).size(13).color(theme.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            toggle,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let mut card = column![top].spacing(8);
        if !manifest.description.is_empty() {
            card = card.push(
                text(manifest.description.clone())
                    .size(14)
                    .color(theme.secondary),
            );
        }
        for permission in &plugin.permissions {
            let colour = if *permission == Permission::FullAccess {
                theme.danger_text
            } else {
                theme.muted
            };
            card = card.push(
                text(format!("• {}", tr(permission.describe())))
                    .size(13)
                    .color(colour),
            );
            // The sites it may reach, to see before turning it on.
            if *permission == Permission::Network {
                let sites = if manifest.domains.is_empty() {
                    tr("none listed").to_owned()
                } else {
                    manifest.domains.join(", ")
                };
                card = card.push(text(format!("   {sites}")).size(13).color(theme.secondary));
            }
        }
        if !plugin.commands.is_empty() {
            let commands: Vec<String> = plugin
                .commands
                .iter()
                .map(|(command, about)| {
                    if about.is_empty() {
                        format!("/{command}")
                    } else {
                        format!("/{command} — {about}")
                    }
                })
                .collect();
            card = card.push(text(commands.join("\n")).size(13).color(theme.secondary));
        }
        if let Some(error) = &plugin.error {
            card = card.push(text(t(error.clone())).size(13).color(theme.danger_text));
        }
        // Remove deletes its files, so it asks first, in the card.
        if self.s.plugin_leaving.as_deref() == Some(plugin.id.as_str()) {
            card = card
                .push(
                    text(tr(
                        "Remove this plugin? Its files and everything it saved are deleted.",
                    ))
                    .size(14)
                    .color(theme.text),
                )
                .push(form::buttons([
                    action(
                        theme,
                        tr("Remove"),
                        Kind::Danger,
                        self.s
                            .plugin_busy
                            .is_none()
                            .then(|| Message::Settings(Event::PluginRemove(plugin.id.clone()))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Cancel"),
                        Kind::Plain,
                        Some(Message::Settings(Event::PluginLeaving(None))),
                    )
                    .into(),
                ]));
            let ground = theme.sidebar;
            return container(card)
                .padding(16)
                .width(Length::Fill)
                .style(move |_| crate::style::rounded(ground, 8))
                .into();
        }
        card = card.push(form::buttons([
            action(
                theme,
                tr("Reload"),
                Kind::Plain,
                (!going).then(|| Message::Settings(Event::PluginReload(plugin.id.clone()))),
            )
            .into(),
            action(
                theme,
                tr("Remove"),
                Kind::Danger,
                self.s
                    .plugin_busy
                    .is_none()
                    .then(|| Message::Settings(Event::PluginLeaving(Some(plugin.id.clone())))),
            )
            .into(),
        ]));
        let ground = theme.sidebar;
        container(card)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(ground, 8))
            .into()
    }

    /// A plugin's card, if the search finds it: its name, its info button,
    /// its gear when it has settings and its switch on top, and what it does
    /// under them while its info is open or the search found it there.
    pub(super) fn plugin(
        self,
        name: &'a str,
        description: &'a str,
        on: bool,
        flip: Pref,
        settings: Option<Extra>,
    ) -> Option<Card<'a>> {
        let group = PluginGroup::of(&flip).unwrap_or(PluginGroup::Tools);
        let home = super::plugin_homes::home(&flip);
        LISTED.with_borrow_mut(|listed| {
            if let Some(listed) = listed {
                listed.push(PluginSwitch {
                    name: name.to_owned(),
                    on,
                    flip: flip.clone(),
                });
            }
        });
        let star = super::tool_plugins::starred(&self.cx.layout.prefs, name);
        let query = &self.s.plugin_search;
        let searched = HOMED.get().is_none() && !query.trim().is_empty();
        let named = searched && (plugin_named(query, name) || plugin_keyed(query, &flip));
        // Only the cards that show are laid out: every view makes them all.
        let shown = match HOMED.get() {
            Some(section) => home == Some(section),
            None => {
                self.s.plugin_filter.shows(on)
                    && (named || plugin_found(query, name, description))
                    && (home.is_none() || star == Some(true) || self.narrowed())
            }
        };
        if !shown {
            // Still counted in Plugins' title.
            return Some(Card {
                home,
                group,
                on,
                starred: false,
                named: false,
                element: None,
            });
        }
        // In a section folded shut, only counted in its heading.
        if HOMED.get().is_none()
            && star != Some(true)
            && !self.narrowed()
            && self
                .cx
                .layout
                .prefs
                .folded_plugin_groups
                .iter()
                .any(|key| key == group.key())
        {
            return Some(Card {
                home,
                group,
                on,
                starred: false,
                named: false,
                element: Some(Space::new().into()),
            });
        }
        let theme = self.cx.look.theme;
        // Found by what it does, the card says it, or why it's there
        // wouldn't show.
        let open = self.s.plugin_info.as_deref() == Some(name) || (searched && !named);
        let mut top = row![
            text(name)
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Length::Fill)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        top = top.push(
            self.cx
                .look
                .icon_button(
                    Icon::CircleInfoFilled,
                    backcord_iced_kit::i18n::tr("What it does"),
                    Message::Settings(Event::PluginInfo(name.to_owned())),
                )
                .size(32.0, 20),
        );
        if let Some(starred) = star {
            top = top.push(
                self.cx
                    .look
                    .icon_button(
                        if starred {
                            Icon::StarFilled
                        } else {
                            Icon::Star
                        },
                        backcord_iced_kit::i18n::tr("Star"),
                        super::tool_plugins::star_message(name),
                    )
                    .size(32.0, 20),
            );
        }
        if let Some(extra) = settings {
            top = top.push(
                self.cx
                    .look
                    .icon_button(
                        Icon::Settings,
                        backcord_iced_kit::i18n::tr("Settings"),
                        show(Some(extra)),
                    )
                    .size(32.0, 20),
            );
        }
        top = top.push(form::toggle(theme, on, Some(pref(flip))));
        let ground = theme.sidebar;
        let mut card = column![top].spacing(10);
        if open {
            card = card.push(
                text(description)
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill),
            );
        }
        Some(Card {
            home,
            group,
            on,
            starred: star == Some(true),
            named,
            element: Some(
                container(card)
                    .padding(16)
                    .width(Length::Fill)
                    .style(move |_| crate::style::rounded(ground, 8))
                    .into(),
            ),
        })
    }

    /// The servers of `ids` that this account is in, each by its name with
    /// a button that does `act` to it; `none` when there are none.
    fn server_list(
        self,
        ids: &[String],
        label: &'static str,
        act: fn(String) -> Pref,
        none: &'static str,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let rows: Vec<Element<'a, Message>> = ids
            .iter()
            .filter_map(|id| self.cx.state.servers.iter().find(|server| server.id == *id))
            .map(|server| {
                row![
                    text(server.name.clone())
                        .size(15)
                        .color(theme.text)
                        .width(Length::Fill),
                    action(
                        theme,
                        label,
                        Kind::Plain,
                        Some(pref(act(server.id.clone())))
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            })
            .collect();
        if rows.is_empty() {
            vec![form::note(theme, none)]
        } else {
            rows
        }
    }

    /// A feature's settings, in a dialog over Settings: its name and Close,
    /// what it does, and its settings on a sunken ground.
    pub(in crate::settings) fn extra_dialog(self, extra: Extra) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let (name, description, options): (&str, &str, Vec<Element<'a, Message>>) = match extra {
            Extra::OnePing
            | Extra::BypassDnd
            | Extra::QuietHours
            | Extra::KeywordNotify
            | Extra::MessageNotifier
            | Extra::SilenceUsers
            | Extra::AntiPing => self.notify_extra(extra),
            Extra::Tweak(tweak) => self.tweak_extra(tweak),
            Extra::Risky(risky) => self.risky_extra(risky),
            Extra::Look(look) => self.look_extra(look),
            Extra::TextExtras(plugin) => self.text_extras_extra(plugin),
            Extra::ViewExtras(plugin) => self.view_extras_extra(plugin),
            Extra::CallRules(call_rules) => self.call_rules_extra(call_rules),
            Extra::GuardExtras(plugin) => self.guard_extras_extra(plugin),
            Extra::Tool(tool) => self.tool_extra(tool),
            Extra::SmallTools(plugin) => self.small_tools_extra(plugin),
            Extra::ImageExtras(plugin) => self.image_extras_extra(plugin),
            Extra::ComposeExtras(plugin) => self.compose_extras_extra(plugin),
            Extra::ReplyExtras(plugin) => self.reply_extras_extra(plugin),
            Extra::OutsideServices(plugin) => self.outside_services_extra(plugin),
            Extra::InspectTools(plugin) => self.inspect_tools_extra(plugin),
            Extra::CallExtras(plugin) => self.call_extras_extra(plugin),
            Extra::SoundExtras(plugin) => self.sound_extras_extra(plugin),
            Extra::ChannelExtras(plugin) => self.channel_extras_extra(plugin),
            Extra::AutoPurge(mode) => self.purge_extra(mode),
            Extra::AutomationExtras(plugin) => self.automation_extras_extra(plugin),
            Extra::LookExtras(plugin) => self.look_extras_extra(plugin),
            Extra::SystemTools(plugin) => self.system_tools_extra(plugin),
            Extra::WebExtras(plugin) => self.web_extras_extra(plugin),
            Extra::CallTools(plugin) => self.call_tools_extra(plugin),
            Extra::FunExtras(plugin) => self.fun_extras_extra(plugin),
            Extra::DeveloperTools(plugin) => self.developer_tools_extra(plugin),
            Extra::OutsideWindow(plugin) => self.outside_window_extra(plugin),
            Extra::Presence(plugin) => self.presence_extra(plugin),
            Extra::KeyboardSounds => {
                use backcord_core::fun_sounds::Switch;
                let chosen = crate::fun::switch(prefs);
                let names = Switch::ALL
                    .iter()
                    .map(|switch| tr(switch.name()).to_owned())
                    .collect();
                let volume = u32::from(prefs.keyboard_volume.unwrap_or(100));
                let options = vec![
                    form::group([
                        form::heading(theme, tr("SWITCH")),
                        form::dropdown(
                            names,
                            Some(chosen.index()),
                            self.s.open == Some(crate::settings::Drop::KeyboardSwitch),
                            Message::Settings(crate::settings::Event::Drop(
                                crate::settings::Drop::KeyboardSwitch,
                            )),
                            |index| pref(Pref::KeyboardSwitch(index)),
                        )
                        .view(look),
                    ]),
                    crate::controls::slider(tr("Volume"), volume, 200, move |value| {
                        pref(Pref::KeyboardVolume(value, false))
                    })
                    .on_release(pref(Pref::KeyboardVolume(volume, true)))
                    .typed(move |value| pref(Pref::KeyboardVolume(value, true)))
                    .view(theme),
                    form::note(
                        theme,
                        tr(
                            "Each choice plays as it's picked. 100% is as loud as the message sound.",
                        ),
                    ),
                    form::note(
                        theme,
                        tr(
                            "Switch recordings: Keyboard sounds from Mechvibes (https://mechvibes.com), by Hai Nguyen, CC BY 4.0.",
                        ),
                    ),
                ];
                (
                    tr("Keyboard Sounds"),
                    tr(
                        "Plays a key's sound as you write in the composer: a letter's, the space bar's, Enter's and Backspace's, each press and release a little different.",
                    ),
                    options,
                )
            }
            Extra::EmulatePlatforms => {
                let chosen = prefs.emulated_platform.unwrap_or(0);
                let mut options = vec![
                    form::heading(theme, tr("PLATFORM TO EMULATE")),
                    form::note(
                        theme,
                        tr(
                            "Discord sees you on it from your next start. Saying you're on a platform you aren't on may get your account flagged: use it at your own risk.",
                        ),
                    ),
                ];
                for indices in PLATFORM_ROWS {
                    let names = indices.map(|index| tr(PLATFORM_NAMES[index]));
                    let current = indices
                        .iter()
                        .position(|index| *index == chosen)
                        .unwrap_or(usize::MAX);
                    options.push(choices(theme, &names, current, move |at| {
                        pref(Pref::EmulatedPlatform(indices[at]))
                    }));
                }
                (
                    tr("Emulate Platforms"),
                    tr(
                        "Chooses the platform Discord sees you on: only the system and client names your connection sends change, as Testcord's do. Where people are online shows with Platform Indicators.",
                    ),
                    options,
                )
            }
            Extra::MessageLogger => {
                use crate::message_log::Setting;
                use backcord_core::message_log::{DEFAULT_FILE_BUDGET_MB, FILE_BUDGETS_MB};
                let own = prefs.message_logger_own.unwrap_or(true);
                let keep = prefs.message_log_keep.unwrap_or(true);
                let files = prefs.message_log_files.unwrap_or(true);
                let ghosts = prefs.ghost_ping_alert.unwrap_or(true);
                let bots = prefs.message_log_ignore_bots.unwrap_or(false);
                let log = |setting| pref(Pref::MessageLog(setting));
                let mut options = vec![
                    switch(
                        tr("Log my own messages"),
                        own,
                        Some(pref(Pref::MessageLoggerOwn(!own))),
                    )
                    .description(tr("Your deleted messages stay, marked deleted, and your edited ones keep what they said before, as others' do."))
                    .view(look),
                    switch(tr("Keep the log after restarting"), keep, Some(log(Setting::Keep(!keep))))
                        .description(tr("The log stays on this computer, encrypted as the messages BACKCORD keeps are; off, it's gone when BACKCORD closes."))
                        .view(look),
                    switch(tr("Save deleted files"), files, Some(log(Setting::Files(!files))))
                        .description(tr("The pictures and files of deleted messages are downloaded and kept, encrypted, while Discord still has them; the oldest go past the space below."))
                        .view(look),
                ];
                if files {
                    let space = prefs.message_log_space.unwrap_or(DEFAULT_FILE_BUDGET_MB);
                    let at = FILE_BUDGETS_MB
                        .iter()
                        .position(|each| *each == space)
                        .unwrap_or(usize::MAX);
                    options.push(form::heading(theme, tr("SPACE FOR FILES")));
                    options.push(choices(theme, &LOG_SPACES, at, move |index| {
                        log(Setting::Space(index))
                    }));
                }
                options.push(
                    switch(tr("Ghost ping warning"), ghosts, Some(log(Setting::GhostPings(!ghosts))))
                        .description(tr("Tells you when a message that mentioned you, @everyone or @here is deleted, and marks it in the log."))
                        .view(look),
                );
                options.push(
                    switch(
                        tr("Ignore bots"),
                        bots,
                        Some(log(Setting::IgnoreBots(!bots))),
                    )
                    .description(tr("Messages from bots and webhooks aren't logged."))
                    .view(look),
                );
                let lists = [
                    (
                        "message-log-users",
                        "IGNORED USERS",
                        &prefs.message_log_users,
                        Setting::Users as fn(String) -> Setting,
                    ),
                    (
                        "message-log-channels",
                        "IGNORED CHANNELS",
                        &prefs.message_log_channels,
                        Setting::Channels,
                    ),
                    (
                        "message-log-servers",
                        "IGNORED SERVERS",
                        &prefs.message_log_servers,
                        Setting::Servers,
                    ),
                ];
                for (id, heading, written, make) in lists {
                    options.push(form::heading(theme, tr(heading)));
                    options.push(
                        form::field(
                            theme,
                            id,
                            tr("IDs, separated by commas"),
                            written.as_deref().unwrap_or_default(),
                        )
                        .padding([8.0, 10.0])
                        .on_input(move |typed| log(make(typed)))
                        .into(),
                    );
                }
                options.push(
                    crate::controls::action(
                        theme,
                        tr("Open Message Log"),
                        crate::controls::Kind::Primary,
                        Some(Message::Logger(crate::message_log::Event::Open)),
                    )
                    .into(),
                );
                (
                    tr("Message Logger"),
                    tr(
                        "Logs deleted and edited messages, wherever they were, in a log you can search.",
                    ),
                    options,
                )
            }
            Extra::SilentTyping => {
                let others = prefs.hide_others_typing.unwrap_or(false);
                (
                    tr("Silent Typing"),
                    tr("Hide that you are typing."),
                    vec![
                        switch(
                            tr("Hide others typing"),
                            others,
                            Some(pref(Pref::HideOthersTyping(!others))),
                        )
                        .description(tr(
                            "Hide other users' typing indicators from above the chat bar.",
                        ))
                        .view(look),
                    ],
                )
            }
            Extra::ViewIcons => (
                tr("View Icons"),
                tr(
                    "Makes avatars and banners in user profiles clickable, and adds View Avatar and View Icon to the menus of people and servers.",
                ),
                vec![
                    form::heading(theme, tr("FORMAT")),
                    form::note(
                        theme,
                        tr("For still pictures. Moving ones always open animated."),
                    ),
                    choices(theme, &FORMATS, prefs.icon_format.unwrap_or(0), |index| {
                        pref(Pref::IconFormat(index))
                    }),
                    form::heading(theme, tr("IMAGE SIZE")),
                    choices(
                        theme,
                        &SIZE_NAMES,
                        prefs.icon_size.unwrap_or(DEFAULT_SIZE),
                        |index| pref(Pref::IconSize(index)),
                    ),
                ],
            ),
            Extra::LarpCord => {
                let button = prefs.larpcord_button.unwrap_or(true);
                (
                    tr("LarpCord"),
                    tr(
                        "How your own account shows on this computer, edited in one panel. Nothing is sent to Discord.",
                    ),
                    vec![
                        switch(
                            tr("Show the pencil button"),
                            button,
                            Some(pref(Pref::LarpCordButton(!button))),
                        )
                        .description(tr(
                            "A pencil on the title bar, by the Inbox, opens the LarpCord panel.",
                        ))
                        .view(look),
                        form::buttons(vec![
                            action(
                                theme,
                                tr("Open LarpCord"),
                                Kind::Primary,
                                Some(Message::LarpCord(crate::larpcord::Event::Open)),
                            )
                            .into(),
                        ]),
                    ],
                )
            }
            Extra::StreamProof => {
                let mut options = vec![
                    form::heading(theme, tr("BUTTON LOCATION")),
                    choices_within(
                        theme,
                        &LOCATIONS.map(tr),
                        prefs.stream_proof_location.unwrap_or(DEFAULT_LOCATION),
                        480.0,
                        |index| pref(Pref::StreamProofLocation(index)),
                    ),
                ];
                options.extend(self.stream_proof_options());
                (
                    tr("Stream Proof"),
                    tr(
                        "Hides messages on your screen while you stream, until you show one. Turn it on and off with its button.",
                    ),
                    options,
                )
            }
            Extra::AutoDelete => {
                let chosen = auto_delete_after(prefs);
                let row = |from: usize| {
                    let labels: [&str; 4] =
                        std::array::from_fn(|at| tr(AUTO_DELETE_AFTER[from + at].0));
                    let current = chosen
                        .checked_sub(from)
                        .filter(|at| *at < 4)
                        .unwrap_or(usize::MAX);
                    choices_within(theme, &labels, current, 480.0, move |at| {
                        pref(Pref::AutoDeleteAfter(from + at))
                    })
                };
                (
                    tr("Auto Delete"),
                    tr(
                        "Deletes the messages you send, anywhere, once they're as old as you choose. Those due while BACKCORD is closed go when it next connects.",
                    ),
                    vec![
                        form::heading(theme, tr("DELETE AFTER")),
                        form::note(
                            theme,
                            tr(
                                "How long after you send a message it's deleted. Turning Auto Delete off forgets the messages still waiting: they stay.",
                            ),
                        ),
                        row(0),
                        row(4),
                    ],
                )
            }
            Extra::AutoBump => {
                let on = prefs.auto_bump.unwrap_or(false);
                let written = prefs.auto_bump_channel.as_deref().unwrap_or_default();
                let status = &self.cx.state.auto_bump;
                let mut channel = vec![
                    form::field(theme, AUTO_BUMP_FIELD, tr("Channel ID"), written)
                        .padding([8.0, 10.0])
                        .on_input(|typed| pref(Pref::AutoBumpChannel(typed)))
                        .into(),
                ];
                // What's wrong with the channel: the id written, then what
                // Discord's side found.
                let problem = if written.trim().is_empty() {
                    None
                } else if backcord_core::extras::auto_bump_channel_id(written).is_none() {
                    Some(tr("This isn't a channel ID: it's 17 to 20 digits, as Copy ID in the channel's menu gives it.").to_owned())
                } else {
                    status
                        .error
                        .as_deref()
                        .filter(|_| on)
                        .map(backcord_iced_kit::i18n::t)
                };
                if let Some(problem) = problem {
                    channel.push(form::error(theme, problem).width(Length::Fill).into());
                }
                let twelve_hour = prefs.twelve_hour_clock;
                let now = backcord_core::clock::now_ms() / 1000;
                let when = |ms: u64| {
                    backcord_iced_kit::i18n::t(backcord_core::clock::calendar(
                        ms / 1000,
                        now,
                        twelve_hour,
                    ))
                };
                let last = status
                    .last_ms
                    .or(prefs.auto_bump_last)
                    .map_or_else(|| tr("Never").to_owned(), when);
                let next = match status.next_ms.filter(|_| on) {
                    Some(next) => when(next),
                    None if on && status.error.is_none() => tr("Once it's set").to_owned(),
                    None => tr("Not planned").to_owned(),
                };
                let line = |label: &'static str, value: String| -> Element<'a, Message> {
                    row![
                        text(tr(label))
                            .size(14)
                            .color(theme.secondary)
                            .width(Length::Fill),
                        text(value).size(14).color(theme.text),
                    ]
                    .spacing(12)
                    .into()
                };
                let mut times = vec![line("Last bump", last), line("Next bump", next)];
                if let Some(answer) = status.answer.clone().filter(|_| on) {
                    times.push(form::note(
                        theme,
                        backcord_iced_kit::i18n::t(format!("DISBOARD answered: {answer}")),
                    ));
                }
                (
                    tr("Auto-bump"),
                    tr(
                        "Sends DISBOARD's /bump in the channel you choose every two hours and a few random minutes, only while you're connected, to keep your server near the top of DISBOARD's list.",
                    ),
                    vec![
                        setting_card(
                            theme,
                            tr("Auto-bump"),
                            None,
                            vec![
                                switch(
                                    tr("Bump automatically"),
                                    on,
                                    Some(pref(Pref::AutoBump(!on))),
                                )
                                .view(look),
                                form::note_in(
                                    tr(
                                        "Automating commands from a user account goes against Discord's and DISBOARD's terms, and may get your account or your server penalised. Use it at your own risk.",
                                    ),
                                    theme.danger_text,
                                ),
                            ],
                        ),
                        setting_card(
                            theme,
                            tr("Channel"),
                            Some(tr(
                                "The ID of a channel you can see, in a server where DISBOARD is.",
                            )),
                            channel,
                        ),
                        setting_card(theme, tr("Bumps"), None, times),
                    ],
                )
            }
            Extra::FakeNitro => {
                use backcord_core::fake_nitro::SIZES;
                let masked = prefs.fake_nitro_masked.unwrap_or(true);
                let received = prefs.fake_nitro_received.unwrap_or(true);
                let size = fake_nitro_size(prefs);
                (
                    tr("Fake Nitro"),
                    tr("Lets you pick any server's emoji and stickers without Nitro: those you can't use are sent as links to their pictures, and such links you receive show as emoji."),
                    vec![
                        form::heading(theme, tr("EMOJI SIZE")),
                        form::note(theme, tr("The size, in pixels, of the emoji pictures you send as links.")),
                        choices_within(
                            theme,
                            &FAKE_NITRO_SIZES,
                            SIZES.iter().position(|known| *known == size).unwrap_or(1),
                            480.0,
                            |index| pref(Pref::FakeNitroSize(index)),
                        ),
                        switch(tr("Use masked links"), masked, Some(pref(Pref::FakeNitroMasked(!masked))))
                            .description(tr("Sends each link under the emoji's or sticker's name, as [name](link), rather than bare."))
                            .view(look),
                        switch(tr("Show received emoji links as emoji"), received, Some(pref(Pref::FakeNitroReceived(!received))))
                            .description(tr("Links to emoji pictures in messages show as the emoji, in the text, without their picture under it."))
                            .view(look),
                    ],
                )
            }
            Extra::BadgeSpoofer => {
                use backcord_core::badge_spoofer::{BADGES, BOOSTS, HOUSES, NITRO};
                let settings = prefs.badge_spoofer();
                let boxed =
                    |label: &'static str, ticked: bool, press: Pref| -> Element<'a, Message> {
                        crate::widgets::press::press(
                            tr(label),
                            crate::widgets::press::Role::Switch(ticked),
                            theme.accent,
                            Some(pref(press.clone())),
                        )
                        .round(4.0, -1.0)
                        .wrap(
                            button(
                                row![
                                    look.checkbox(ticked, false),
                                    text(tr(label))
                                        .size(14)
                                        .color(theme.text)
                                        .width(Length::Fill)
                                ]
                                .spacing(10)
                                .align_y(Alignment::Center),
                            )
                            .padding(0)
                            .width(Length::Fill)
                            .on_press(pref(press))
                            .style(|_, _| iced::widget::button::Style::default()),
                        )
                    };
                // Two to a row, in their list's order.
                let grid = |labels: Vec<Element<'a, Message>>| -> Element<'a, Message> {
                    let mut rows = column![].spacing(10);
                    let mut labels = labels.into_iter();
                    while let Some(first) = labels.next() {
                        let second = labels
                            .next()
                            .unwrap_or_else(|| Space::new().width(Length::Fill).into());
                        rows = rows.push(row![first, second].spacing(12));
                    }
                    rows.into()
                };
                let levels = |list: &'static [backcord_core::badge_spoofer::Spoofable],
                              mask: u16,
                              make: fn(usize, bool) -> Pref| {
                    list.iter()
                        .enumerate()
                        .map(|(index, badge)| {
                            let ticked =
                                backcord_core::badge_spoofer::BadgeSpoofer::picked(mask, index);
                            boxed(badge.label, ticked, make(index, !ticked))
                        })
                        .collect::<Vec<_>>()
                };
                let tick = |index: usize| -> Element<'a, Message> {
                    let ticked = settings.has(index);
                    crate::widgets::press::press(
                        tr(BADGES[index].label),
                        crate::widgets::press::Role::Switch(ticked),
                        theme.accent,
                        Some(pref(Pref::SpoofedBadge(index, !ticked))),
                    )
                    .round(4.0, -1.0)
                    .wrap(
                        button(
                            row![
                                look.checkbox(ticked, false),
                                text(tr(BADGES[index].label))
                                    .size(14)
                                    .color(theme.text)
                                    .width(Length::Fill)
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        )
                        .padding(0)
                        .width(Length::Fill)
                        .on_press(pref(Pref::SpoofedBadge(index, !ticked)))
                        .style(|_, _| iced::widget::button::Style::default()),
                    )
                };
                let mut options = vec![
                    form::heading(theme, tr("BADGES")),
                    form::note(
                        theme,
                        tr(
                            "Your profile shows them in Discord's order, with Discord's own pictures.",
                        ),
                    ),
                ];
                // Two to a row, in Discord's order down each row.
                let mut ticks = column![].spacing(10);
                for pair in (0..BADGES.len()).collect::<Vec<_>>().chunks(2) {
                    let second: Element<'a, Message> = match pair.get(1) {
                        Some(index) => tick(*index),
                        None => Space::new().width(Length::Fill).into(),
                    };
                    ticks = ticks.push(row![tick(pair[0]), second].spacing(12));
                }
                options.push(ticks.into());
                options.push(form::heading(theme, tr("HYPESQUAD HOUSE")));
                options.push(grid(levels(&HOUSES, settings.house, Pref::SpoofedHouse)));
                options.push(form::heading(theme, tr("NITRO")));
                options.push(grid(levels(&NITRO, settings.nitro, Pref::SpoofedNitro)));
                options.push(form::heading(theme, tr("SERVER BOOSTER")));
                options.push(grid(levels(&BOOSTS, settings.boost, Pref::SpoofedBoost)));
                options.push(
                    switch(
                        tr("Show my real badges too"),
                        settings.keep_real,
                        Some(pref(Pref::SpoofRealBadges(!settings.keep_real))),
                    )
                    .description(tr("The badges your profile really has stay beside those chosen. Chosen house, Nitro or boost badges take the place of your own of that kind."))
                    .view(look),
                );
                (
                    tr("Badge Spoofer"),
                    tr(
                        "Shows the Discord badges you choose on your own profile, as if you had them. Only you see them, in BACKCORD on this computer: nothing is sent to Discord.",
                    ),
                    options,
                )
            }
            Extra::StreamBitrate => {
                use backcord_core::backcord_discord::stream_connection::STREAM_BITRATES;
                let names = STREAM_BITRATES.map(|mbps| match mbps {
                    2 => "2 Mbit/s",
                    5 => "5 Mbit/s",
                    10 => "10 Mbit/s",
                    15 => "15 Mbit/s",
                    _ => "20 Mbit/s",
                });
                let chosen = prefs.stream_bitrate.unwrap_or(10);
                let current = STREAM_BITRATES
                    .iter()
                    .position(|mbps| *mbps == chosen)
                    .unwrap_or(2);
                (
                    tr("Stream Bitrate"),
                    tr(
                        "Lets your screen share use up to the bit rate you choose, from 2 to 20 Mbit/s. Your connection still sets the limit.",
                    ),
                    vec![
                        form::heading(theme, tr("MOST BIT RATE")),
                        choices_within(theme, &names, current, 480.0, |at| {
                            pref(Pref::StreamBitrate(STREAM_BITRATES[at]))
                        }),
                        form::note(
                            theme,
                            tr(
                                "Discord's client uses 3.5 Mbit/s up to 720p and 9 Mbit/s above. It takes effect from the next stream.",
                            ),
                        ),
                    ],
                )
            }
            Extra::StreamPreview => {
                let picture = prefs
                    .custom_stream_preview
                    .as_deref()
                    .and_then(|path| std::path::Path::new(path).file_name())
                    .map(|name| name.to_string_lossy().into_owned());
                let mut options = vec![form::heading(theme, tr("PICTURE"))];
                options.push(
                    text(picture.unwrap_or_else(|| tr("None chosen").to_owned()))
                        .size(14)
                        .color(theme.text)
                        .width(Length::Fill)
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .into(),
                );
                let mut buttons = row![action(
                    theme,
                    tr("Choose a Picture"),
                    Kind::Plain,
                    Some(Message::Settings(Event::PickStreamPreview)),
                )]
                .spacing(8);
                if prefs.custom_stream_preview.is_some() {
                    buttons = buttons.push(action(
                        theme,
                        tr("Remove"),
                        Kind::Danger,
                        Some(pref(Pref::StreamPreview(None))),
                    ));
                }
                options.push(buttons.into());
                options.push(form::note(
                    theme,
                    tr("PNG, JPEG, GIF or WebP, shown at up to 512 by 288. It doesn't show while your stream previews are hidden."),
                ));
                (
                    tr("Custom Stream Preview"),
                    tr(
                        "The preview others see of your stream is a picture you choose, not your screen.",
                    ),
                    options,
                )
            }
            Extra::SoundPad => {
                let sounds = prefs.soundpad_sounds.clone().unwrap_or_default();
                let mut options = vec![
                    form::heading(theme, tr("SOUNDS")),
                    form::note(
                        theme,
                        tr(
                            "Play sends one into your call, mixed with your microphone, and plays it here too. Nothing goes while you're muted.",
                        ),
                    ),
                ];
                for (index, path) in sounds.iter().enumerate() {
                    let name = std::path::Path::new(path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    options.push(
                        row![
                            text(name)
                                .size(14)
                                .color(theme.text)
                                .width(Length::Fill)
                                .wrapping(text::Wrapping::WordOrGlyph),
                            action(
                                theme,
                                tr("Play"),
                                Kind::Primary,
                                Some(Message::Settings(Event::SoundPadPlay(index))),
                            ),
                            look.icon_button(
                                Icon::Trash,
                                tr("Remove"),
                                pref(Pref::SoundPadRemove(index))
                            )
                            .size(32.0, 18),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .into(),
                    );
                }
                options.push(
                    row![
                        action(
                            theme,
                            tr("Add Sounds"),
                            Kind::Plain,
                            Some(Message::Settings(Event::PickSoundPad)),
                        ),
                        action(
                            theme,
                            tr("Stop"),
                            Kind::Plain,
                            Some(Message::Settings(Event::SoundPadStop)),
                        ),
                    ]
                    .spacing(8)
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("MP3, Ogg or WAV, up to two minutes each."),
                ));
                (
                    tr("SoundPad"),
                    tr(
                        "Plays sound files of yours into the call through your microphone, from this feature's settings.",
                    ),
                    options,
                )
            }
            Extra::PluginConsole => {
                let lines = backcord_core::plugins::console();
                let shown = if lines.is_empty() {
                    tr("Nothing yet: what plugins print, and their errors, show here.").to_owned()
                } else {
                    lines[lines.len().saturating_sub(200)..].join("\n")
                };
                (
                    tr("Plugin Console"),
                    tr("What custom plugins print, and their errors, newest last."),
                    vec![
                        text(shown).size(13).color(theme.text).into(),
                        form::buttons([action(
                            theme,
                            tr("Clear"),
                            Kind::Plain,
                            Some(Message::Settings(Event::PluginConsoleClear)),
                        )
                        .into()]),
                    ],
                )
            }
            Extra::ShowMeYourName => {
                let chosen = prefs
                    .name_format
                    .unwrap_or(0)
                    .min(crate::name_tags::NAME_FORMATS.len() - 1);
                let options = vec![
                    form::heading(theme, tr("FORMAT")),
                    choices(
                        theme,
                        &crate::name_tags::NAME_FORMATS.map(tr),
                        chosen,
                        |index| pref(Pref::NameFormat(index)),
                    ),
                ];
                (
                    tr("Show Me Your Name"),
                    tr(
                        "What shows in brackets after the name on each message. A name already shown isn't shown twice.",
                    ),
                    options,
                )
            }
            Extra::StaffTags => {
                let kinds = [
                    (
                        prefs.staff_owner,
                        "Owner",
                        "The server's owner, with a crown.",
                    ),
                    (
                        prefs.staff_admin,
                        "Administrators",
                        "Those whose roles give Administrator, marked ADMIN.",
                    ),
                    (
                        prefs.staff_moderator,
                        "Moderators",
                        "Those who may manage messages, kick, ban or time out members, marked MOD.",
                    ),
                ];
                let options = kinds
                    .into_iter()
                    .enumerate()
                    .map(|(index, (kept, name, about))| {
                        let on = kept.unwrap_or(true);
                        switch(tr(name), on, Some(pref(Pref::StaffShown(index, !on))))
                            .description(tr(about))
                            .view(look)
                    })
                    .collect();
                (
                    tr("Staff Tags"),
                    tr(
                        "Which of a server's staff are marked by their name. The member list always crowns the owner.",
                    ),
                    options,
                )
            }
            Extra::ClickActions
            | Extra::ReplyPings
            | Extra::SilentToggle
            | Extra::TextReplace
            | Extra::ScheduledMessages => {
                super::composing::dialog(self.cx, &self.s.composing, extra)
            }
            Extra::SendTimestamps => super::quick_tools::dialog(self.cx),
            Extra::ChatWin => super::chatwin_page::dialog(self.cx),
            Extra::CustomCommands | Extra::Signature | Extra::WordGuard | Extra::MessageBurst => {
                super::compose_plus::dialog(self.cx, extra)
            }
            Extra::SecretGuard | Extra::UndoSend | Extra::ConfirmMentions => {
                super::sendguard_settings::dialog(self.cx, extra)
            }
            Extra::ChatExtras(switch) => super::chat_extras_page::dialog(self.cx, switch),
            Extra::TimedMessages => {
                let chosen = timed_after(prefs);
                let row = |from: usize| {
                    let labels: [&str; 4] = std::array::from_fn(|at| tr(TIMED_AFTER[from + at].0));
                    let current = chosen
                        .checked_sub(from)
                        .filter(|at| *at < 4)
                        .unwrap_or(usize::MAX);
                    choices_within(theme, &labels, current, 480.0, move |at| {
                        pref(Pref::TimedAfter(from + at))
                    })
                };
                (
                    tr("Timed Messages"),
                    tr(
                        "While the clock beside the composer is lit, each message you send is deleted after this time.",
                    ),
                    vec![form::heading(theme, tr("DELETE AFTER")), row(0), row(4)],
                )
            }
            Extra::VoiceStats => {
                let summary = backcord_core::voice_stats::summary();
                let duration = backcord_core::voice_stats::duration;
                let mut rows: Vec<Element<'a, Message>> = vec![
                    form::heading(theme, tr("TIME IN VOICE")),
                    form::note(
                        theme,
                        format!(
                            "{}: {}  ·  {}: {}  ·  {}: {}",
                            tr("Today"),
                            duration(summary.today),
                            tr("Last 7 days"),
                            duration(summary.week),
                            tr("Total"),
                            duration(summary.total)
                        ),
                    ),
                ];
                if !summary.top.is_empty() {
                    rows.push(form::heading(theme, tr("TOP CHANNELS")));
                    for (name, seconds) in summary.top {
                        rows.push(form::note(theme, format!("{name}: {}", duration(seconds))));
                    }
                }
                if !summary.people.is_empty() {
                    rows.push(form::heading(theme, tr("TOP PEOPLE")));
                    for (name, seconds) in summary.people {
                        rows.push(form::note(theme, format!("{name}: {}", duration(seconds))));
                    }
                }
                (
                    tr("Voice Stats"),
                    tr(
                        "Counted while the plug-in is on, kept only on this PC, each account's on its own.",
                    ),
                    rows,
                )
            }
            Extra::QuickReactions => (
                tr("Custom Quick Reactions"),
                tr(
                    "The hover bar and a message's menu offer the reactions you choose, more than three, instead of your most used.",
                ),
                vec![
                    form::heading(theme, tr("REACTIONS")),
                    form::field(
                        theme,
                        "quick-reactions",
                        "👍 ❤️ 😂 🔥 👀 🎉",
                        prefs.quick_reactions.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::QuickReactions(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "Emoji separated by spaces; the hover bar shows up to six. Empty: your six most used.",
                        ),
                    ),
                ],
            ),
            Extra::ContentWarning => (
                tr("Content Warning"),
                tr(
                    "Covers the messages that say one of the words you choose with a blur: a click shows them.",
                ),
                vec![
                    form::heading(theme, tr("WORDS")),
                    form::field(
                        theme,
                        "content-warned",
                        "spoiler, gore",
                        prefs.content_warned.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::ContentWarned(typed)))
                    .into(),
                    form::note(theme, tr("Words separated by commas; case doesn't matter.")),
                ],
            ),
            Extra::UrlHighlighter => (
                tr("URL Highlighter"),
                tr("Highlights the links whose address has one of the words you choose."),
                vec![
                    form::heading(theme, tr("WORDS")),
                    form::field(
                        theme,
                        "url-patterns",
                        "github.com, docs.rs",
                        prefs.url_patterns.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::UrlPatterns(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "Words separated by commas; a link whose address has one is highlighted.",
                        ),
                    ),
                ],
            ),
            Extra::AutoTranslate => (
                tr("Auto Translate"),
                tr(
                    "Adds Auto Translate to a channel's or DM's menu: there, the newest messages of others are translated as they come, with the translation service chosen in Settings → Language; those already in your language are left alone.",
                ),
                vec![
                    form::heading(theme, tr("PEOPLE")),
                    form::field(
                        theme,
                        "auto-translate-people",
                        "123456789012345678",
                        prefs.auto_translate_people.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::AutoTranslatePeople(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "Their newest messages are translated in every channel and DM, as those of the channels turned on are. User IDs separated by commas.",
                        ),
                    ),
                ],
            ),
            Extra::WhitelistedEmojis => (
                tr("Whitelisted Emojis"),
                tr(WHITELIST_ABOUT),
                vec![
                    form::heading(theme, tr("EMOJI")),
                    form::field(
                        theme,
                        "emoji-whitelist",
                        "👍 ❤️ :kekw:",
                        prefs.emoji_whitelist.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::EmojiWhitelist(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr("Emoji or their names, separated by spaces or commas."),
                    ),
                ],
            ),
            Extra::SoloAudio => (
                tr("Solo Audio"),
                tr(SOLO_AUDIO_ABOUT),
                vec![
                    form::heading(theme, tr("PEOPLE")),
                    form::field(
                        theme,
                        "solo-people",
                        "123456789012345678, 987654321098765432",
                        prefs.solo_people.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::SoloPeople(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "User IDs separated by commas. Copy ID is in a person's menu with Developer Mode on.",
                        ),
                    ),
                ],
            ),
            Extra::IgnoreCalls => (
                tr("Ignore Calls"),
                tr(IGNORE_CALLS_ABOUT),
                vec![
                    form::heading(theme, tr("PEOPLE AND GROUPS")),
                    form::field(
                        theme,
                        "ignored-callers",
                        "123456789012345678, 987654321098765432",
                        prefs.ignored_callers.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::IgnoredCallers(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "User IDs, or group DM IDs, separated by commas. Copy ID is in the menus with Developer Mode on.",
                        ),
                    ),
                ],
            ),
            Extra::UniversalVolume => {
                let names = UNIVERSAL_LEVELS.map(|level| match level {
                    25 => "25%",
                    50 => "50%",
                    75 => "75%",
                    100 => "100%",
                    125 => "125%",
                    150 => "150%",
                    _ => "200%",
                });
                let chosen = prefs.universal_volume_level.unwrap_or(100);
                let current = UNIVERSAL_LEVELS
                    .iter()
                    .position(|level| *level == chosen)
                    .unwrap_or(3);
                (
                    tr("Universal Volume"),
                    tr(UNIVERSAL_VOLUME_ABOUT),
                    vec![
                        form::heading(theme, tr("VOLUME")),
                        choices_within(theme, &names, current, 480.0, |at| {
                            pref(Pref::UniversalVolumeLevel(UNIVERSAL_LEVELS[at]))
                        }),
                        form::note(
                            theme,
                            tr("100% plays people as they come, as a volume slider's middle does."),
                        ),
                    ],
                )
            }
            Extra::UiTweak(tweak) => self.ui_tweak_extra(tweak),
            Extra::SysplusKeepAwake => self.sysplus_awake_extra(),
            Extra::RememberYou => super::people_plus::dialog(self.cx),
            Extra::StatusAlerts => super::localedit::status_dialog(self.cx),
            Extra::LocalEdits => super::localedit::edits_dialog(self.cx),
            Extra::ClientBlock => (
                tr("Client Side Block"),
                tr(CLIENT_BLOCK_ABOUT),
                vec![
                    form::heading(theme, tr("PEOPLE")),
                    form::field(
                        theme,
                        "client-blocked",
                        "123456789012345678, 987654321098765432",
                        prefs.client_blocked.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::ClientBlocked(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "User IDs separated by commas. Copy ID is in a person's menu with Developer Mode on.",
                        ),
                    ),
                ],
            ),
            Extra::SoundTriggers => (
                tr("Sound Triggers"),
                tr(
                    "Someone's new message in the chat you have open that says one of these plays a chime.",
                ),
                vec![
                    form::heading(theme, tr("WORDS AND EMOJI")),
                    form::field(
                        theme,
                        "sound-trigger-words",
                        "hello, gg, 💀",
                        prefs.sound_trigger_words.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::SoundTriggerWords(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr("Separated by commas. Words count whole, in any case; emoji anywhere."),
                    ),
                ],
            ),
            Extra::Husk => (
                tr("Husk"),
                tr("The emoji Husk's button reacts with."),
                vec![
                    form::heading(theme, tr("EMOJI")),
                    form::field(
                        theme,
                        "husk-emoji",
                        crate::fun::HUSK,
                        prefs.husk_emoji.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::HuskEmoji(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr("One emoji, as you'd write it in a message. Empty for 💀."),
                    ),
                ],
            ),
            Extra::PunishmentCommands => (
                tr("Punishment Commands"),
                tr("What your moderation bot's commands start with."),
                vec![
                    form::heading(theme, tr("PREFIX")),
                    form::field(
                        theme,
                        "punish-prefix",
                        crate::mod_tools::PREFIX,
                        prefs.punish_prefix.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::PunishPrefix(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "Such as ! or ?. Empty for !. The command is written in the composer, never sent by itself.",
                        ),
                    ),
                ],
            ),
            Extra::BetterBanReasons => (
                tr("Better Ban Reasons"),
                tr("Your own reasons, offered in the ban dialog after Discord's."),
                vec![
                    form::heading(theme, tr("REASONS")),
                    form::field(
                        theme,
                        "ban-reasons",
                        "Spam; Raid; Alt account",
                        prefs.ban_reasons.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::BanReasons(typed)))
                    .into(),
                    form::note(theme, tr("Separated by semicolons.")),
                ],
            ),
            Extra::CollapsibleUi => {
                let channels = prefs.collapse_channels.unwrap_or(true);
                let card = prefs.collapse_card.unwrap_or(false);
                (
                    tr("Collapsible UI"),
                    tr(COLLAPSIBLE_ABOUT),
                    vec![
                        switch(
                            tr("Hide the channel list"),
                            channels,
                            Some(pref(Pref::CollapseChannels(!channels))),
                        )
                        .description(tr("The channels and your account card go too: only the chat and the member list stay."))
                        .view(look),
                        switch(
                            tr("Hide your account card"),
                            card,
                            Some(pref(Pref::CollapseCard(!card))),
                        )
                        .description(tr("The card at the foot of the channel list, with your mic and headphones, while the channels stay."))
                        .view(look),
                    ],
                )
            }
            Extra::Timezones => (
                tr("Timezones"),
                tr(TIMEZONES_ABOUT),
                vec![
                    form::heading(theme, tr("TIMEZONES")),
                    form::field(
                        theme,
                        "user-timezones",
                        "123456789012345678 +1",
                        prefs.user_timezones.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::UserTimezones(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "A user ID and their offset from UTC for each person, separated by commas: 123456789012345678 +1, 987654321098765432 -5:30. Discord doesn't share people's timezones, so you write them.",
                        ),
                    ),
                ],
            ),
            Extra::CustomUserColors => (
                tr("Custom User Colors"),
                tr(USER_COLORS_ABOUT),
                vec![
                    form::heading(theme, tr("COLOURS")),
                    form::field(
                        theme,
                        "user-colors",
                        "123456789012345678 #ff8800",
                        prefs.user_colors.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::UserColors(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "A user ID and a hex colour for each person, separated by commas: 123456789012345678 #ff8800, 987654321098765432 #33ccff. Copy ID is in a person's menu with Developer Mode on.",
                        ),
                    ),
                ],
            ),
            Extra::StickerBlocker => (
                tr("Sticker Blocker"),
                tr(STICKER_BLOCKER_ABOUT),
                vec![
                    form::heading(theme, tr("STICKERS")),
                    form::field(
                        theme,
                        "blocked-stickers",
                        tr("Sticker IDs or names"),
                        prefs.blocked_stickers.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::BlockedStickers(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "Sticker IDs or names separated by commas; Block Sticker in a message's menu adds its stickers here.",
                        ),
                    ),
                ],
            ),
            Extra::TriggerWarning => (
                tr("Trigger Warning"),
                tr(TRIGGER_WARNING_ABOUT),
                vec![
                    form::heading(theme, tr("WORDS")),
                    form::field(
                        theme,
                        "trigger-words",
                        tr("spider, gore"),
                        prefs.trigger_words.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::TriggerWords(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "Words separated by commas; case doesn't matter. They're looked for in file names and links.",
                        ),
                    ),
                ],
            ),
            Extra::GifTransfer => (
                tr("GIF Transfer"),
                tr(GIF_TRANSFER_ABOUT),
                vec![form::buttons([
                    action(
                        theme,
                        tr("Export Favorites…"),
                        Kind::Plain,
                        Some(Message::Settings(Event::ExportGifs)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Import Favorites…"),
                        Kind::Plain,
                        Some(Message::Settings(Event::ImportGifs)),
                    )
                    .into(),
                ])],
            ),
            Extra::BlockKeywords => (
                tr("Block Keywords"),
                tr(BLOCK_KEYWORDS_ABOUT),
                vec![
                    form::heading(theme, tr("WORDS")),
                    form::field(
                        theme,
                        "blocked-words",
                        tr("spoiler, giveaway"),
                        prefs.blocked_words.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| pref(Pref::BlockedWords(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr(
                            "Words or phrases separated by commas; case doesn't matter. Your own messages always show.",
                        ),
                    ),
                ],
            ),
            Extra::AutoZip => {
                let list: &'a str = prefs
                    .auto_zip_types
                    .as_deref()
                    .unwrap_or(backcord_core::extras::AUTO_ZIP_DEFAULT);
                (
                    tr("Auto ZIP"),
                    tr(
                        "Files of the types you list are sent packed in a ZIP, as name.zip. Discord can't block or scan what's inside, and people open it with any archive manager.",
                    ),
                    vec![
                        form::heading(theme, tr("FILE TYPES")),
                        form::field(theme, "auto-zip-types", "exe, psd, blend", list)
                            .on_input(|typed| pref(Pref::AutoZipTypes(typed)))
                            .into(),
                        form::note(theme, tr("Extensions separated by commas.")),
                    ],
                )
            }
            Extra::FileHost => {
                use backcord_core::backcord_discord::file_hosts::{
                    CUSTOM_FIELD, CUSTOM_LINK, HOSTS,
                };
                let names: Vec<&str> = HOSTS
                    .iter()
                    .map(|(name, _, _)| *name)
                    .chain([tr("Your own host")])
                    .collect();
                let mut options = vec![
                    form::heading(theme, tr("HOST")),
                    choices_within(theme, &names, crate::file_hosts::host(prefs), 480.0, |at| {
                        pref(Pref::FileHost(at))
                    }),
                ];
                if crate::file_hosts::host(prefs) == HOSTS.len() {
                    let fields: [(&str, &str, &'a str, &'a Option<String>); 4] = [
                        (
                            "UPLOAD ADDRESS",
                            "file-host-url",
                            "https://zipline.example.com/api/upload",
                            &prefs.file_host_url,
                        ),
                        (
                            "AUTHORIZATION",
                            "file-host-token",
                            tr("Your token"),
                            &prefs.file_host_token,
                        ),
                        (
                            "FILE FIELD",
                            "file-host-field",
                            CUSTOM_FIELD,
                            &prefs.file_host_field,
                        ),
                        (
                            "LINK IN THE ANSWER",
                            "file-host-link",
                            CUSTOM_LINK,
                            &prefs.file_host_link,
                        ),
                    ];
                    for (at, (heading, id, placeholder, value)) in fields.into_iter().enumerate() {
                        options.push(form::heading(theme, tr(heading)));
                        options.push(
                            form::field(
                                theme,
                                id,
                                placeholder,
                                value.as_deref().unwrap_or_default(),
                            )
                            .on_input(move |typed| pref(Pref::FileHostCustom(at, typed)))
                            .into(),
                        );
                    }
                    options.push(form::note(
                        theme,
                        tr("For Zipline, Nest or any host that takes a file in a form, as ShareX's custom uploaders do. The link is read from the JSON answer at the dotted path given (files.0.url for Zipline); left empty, the whole answer is the link. The token is kept on this computer."),
                    ));
                }
                (
                    tr("External Upload"),
                    tr(
                        "The + in the composer offers Upload to the host you choose: the file goes there and its link goes in your message. Catbox keeps files up to 200 MB; Litterbox takes up to 1 GB and deletes them after the time chosen. No account needed; anyone with the link can download it.",
                    ),
                    options,
                )
            }
            Extra::StatusCycler => {
                use crate::status_cycler::{Event as Cycle, MINUTES, MOST};
                let cycle = |event| Message::StatusCycler(event);
                let statuses = prefs.status_cycler_statuses.clone().unwrap_or_default();
                let full = statuses.len() >= MOST;
                let draft: &'a str = &self.s.status_draft;
                let mut options = vec![form::heading(theme, tr("STATUSES"))];
                for (index, status) in statuses.iter().enumerate() {
                    options.push(
                        row![
                            text(status.clone())
                                .size(14)
                                .color(theme.text)
                                .width(Length::Fill)
                                .wrapping(text::Wrapping::WordOrGlyph),
                            look.icon_button(
                                Icon::Trash,
                                tr("Remove"),
                                pref(Pref::StatusCyclerRemove(index))
                            )
                            .size(32.0, 18),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .into(),
                    );
                }
                let adding = !full && !draft.trim().is_empty();
                options.push(form::beside(
                    form::field(theme, "status-cycler-draft", tr("A status to add"), draft)
                        .on_input(move |typed| cycle(Cycle::Draft(typed)))
                        .on_submit(cycle(Cycle::Add)),
                    action(
                        theme,
                        tr("Add"),
                        Kind::Primary,
                        adding.then(|| cycle(Cycle::Add)),
                    ),
                ));
                let names = MINUTES.map(|minutes| match minutes {
                    1 => tr("1 minute"),
                    2 => tr("2 minutes"),
                    5 => tr("5 minutes"),
                    10 => tr("10 minutes"),
                    _ => tr("30 minutes"),
                });
                let chosen = prefs.status_cycler_minutes.unwrap_or(5);
                let current = MINUTES.iter().position(|m| *m == chosen).unwrap_or(2);
                options.push(form::heading(theme, tr("CHANGES EVERY")));
                options.push(choices_within(theme, &names, current, 480.0, |at| {
                    pref(Pref::StatusCyclerMinutes(MINUTES[at]))
                }));
                options.push(form::note(
                    theme,
                    tr("Up to 20 statuses. The status goes through Discord, so everyone sees it change; a minute is the shortest wait, as faster looks like a selfbot."),
                ));
                (
                    tr("Status Cycler"),
                    tr(
                        "Your custom status changes to the next of the statuses you list, every few minutes, round and round.",
                    ),
                    options,
                )
            }
            Extra::AutoVoiceStatus => {
                let colors = crate::field::Colors {
                    ground: iced::Color::TRANSPARENT,
                    text: theme.text,
                    placeholder: theme.muted,
                    selection: theme.selection,
                };
                let field = crate::field::Field::new(
                    &self.s.auto_status,
                    iced::widget::Id::new(AUTO_STATUS_FIELD),
                    tr("What's going on in the channel?").to_owned(),
                    |event| Message::Settings(Event::AutoStatus(event)),
                    colors,
                )
                .size(14.0)
                .lines(3.0)
                .passes(crate::app::focus::passes_tab)
                .markdown()
                .emoji(crate::composer::field_emoji(self.cx, &self.s.auto_status))
                .padding(iced::Padding::from([8.0, 10.0]));
                let buttons = column![
                    crate::composer::composer_button(
                        self.cx,
                        Icon::Smile,
                        tr("Add an emoji"),
                        20,
                        theme.secondary,
                        Some(Message::Format(crate::format::Event::AutoStatusEmoji)),
                    ),
                    crate::format::button(self.cx, crate::format::Target::AutoStatus),
                ]
                .spacing(2);
                let (ground, edge) = (theme.sunken, theme.outline_field);
                let learn = prefs.auto_voice_status_learn.unwrap_or(false);
                let plain_field = |id: &'static str,
                                   placeholder: &'static str,
                                   value: Option<&'a String>,
                                   write: fn(String) -> Pref|
                 -> Element<'a, Message> {
                    form::field(theme, id, tr(placeholder), value.map_or("", String::as_str))
                        .padding([8.0, 10.0])
                        .on_input(move |typed| pref(write(typed)))
                        .into()
                };
                let written = self.s.auto_status.text();
                let left = 500_i64 - written.chars().count() as i64;
                let shown: Element<'a, Message> = match &self.s.auto_status_shown {
                    Some(body) => self.cx.body_view(
                        body,
                        crate::profile::body::BIO_ROW,
                        0,
                        crate::markdown::Look {
                            size: 14.0,
                            line_height: 18.0,
                            ink: theme.text,
                        },
                    ),
                    None => text(tr("No status")).size(14).color(theme.muted).into(),
                };
                let status = vec![
                    container(
                        row![
                            field,
                            container(buttons).padding(iced::Padding::ZERO.top(4).right(4))
                        ]
                        .spacing(2),
                    )
                    .height(90)
                    .width(Length::Fill)
                    .style(move |_| crate::style::outlined(ground, edge, 8.0))
                    .into(),
                    text(if left < 0 {
                        backcord_iced_kit::i18n::t(format!("{} characters too many", -left))
                    } else {
                        backcord_iced_kit::i18n::t(format!("{left} characters left"))
                    })
                    .size(12)
                    .color(if left < 0 {
                        theme.danger_text
                    } else {
                        theme.muted
                    })
                    .into(),
                ];
                (
                    tr("Auto Voice Status"),
                    tr(
                        "Whenever the status of the voice channel you're in is empty or changed, puts back the one you chose, with its emoji and formatting, where you may set it.",
                    ),
                    vec![
                        setting_card(theme, tr("Preview"), None, vec![shown]),
                        setting_card(
                            theme,
                            tr("Status With Emoji"),
                            Some(tr("Markdown and emoji, as in a message: select text and pick a style, or pick an emoji. It's set at most five times a minute, so someone changing it back doesn't start a fight.")),
                            status,
                        ),
                        setting_card(
                            theme,
                            tr("Status No Emoji"),
                            Some(tr("Set instead where you lack the permission to use external emoji.")),
                            vec![plain_field(
                                "auto-status-plain",
                                "Status without emoji",
                                prefs.auto_voice_status_plain.as_ref(),
                                Pref::AutoVoiceStatusPlain,
                            )],
                        ),
                        setting_card(
                            theme,
                            tr("Learn Mode"),
                            None,
                            vec![switch(tr("Learn from the voice channel"), learn, Some(pref(Pref::AutoVoiceStatusLearn(!learn))))
                                .description(tr("Turn it on, set the status by hand on the voice channel, and it's copied into Status With Emoji. Then turn it off."))
                                .view(look)],
                        ),
                        setting_card(
                            theme,
                            tr("Excluded Channels"),
                            Some(tr("Ids of the voice channels left alone, separated by commas.")),
                            vec![plain_field(
                                "auto-status-excluded",
                                "Channel ids",
                                prefs.auto_voice_status_excluded.as_ref(),
                                Pref::AutoVoiceStatusExcluded,
                            )],
                        ),
                    ],
                )
            }
            Extra::CustomActivity => {
                let kept = prefs.custom_activity_data.as_ref();
                let data = kept.cloned().unwrap_or_default();
                let field = |at: usize| -> Element<'a, Message> {
                    let (id, heading, placeholder) = ACTIVITY_FIELDS[at];
                    column![
                        form::heading(theme, tr(heading)),
                        form::field(theme, id, tr(placeholder), activity_text(kept, at))
                            .padding([8.0, 10.0])
                            .on_input(move |typed| pref(Pref::CustomActivityText(at, typed))),
                    ]
                    .spacing(6)
                    .width(Length::Fill)
                    .into()
                };
                let pair = |left: usize, right: usize| -> Element<'a, Message> {
                    row![field(left), field(right)].spacing(12).into()
                };
                let kind = ACTIVITY_KINDS
                    .iter()
                    .position(|(_, kind)| *kind == data.kind)
                    .unwrap_or(0);
                // How others see it: Discord's card, and its buttons.
                let mut preview: Vec<Element<'a, Message>> = Vec::new();
                match &self.s.activity_preview {
                    Some(shown) => {
                        let inks = crate::profile::look::Inks::new(theme, None, theme.panel);
                        preview.push(crate::profile::activity::activity_card_view(
                            self.cx, shown, &inks, None,
                        ));
                    }
                    None => preview.push(form::note(theme, tr("Write a name to see it."))),
                }
                let mut what = vec![choices_within(
                    theme,
                    &ACTIVITY_KINDS.map(|(name, _)| tr(name)),
                    kind,
                    CARD_CHOICES,
                    |at| pref(Pref::CustomActivityKind(ACTIVITY_KINDS[at].1)),
                )];
                if data.kind == 1 {
                    what.push(field(6));
                }
                let mut times = vec![choices_within(
                    theme,
                    &ACTIVITY_TIMES.map(tr),
                    usize::from(data.times.min(3)),
                    CARD_CHOICES,
                    |at| pref(Pref::CustomActivityTimes(at as u8)),
                )];
                if data.times == 3 {
                    times.push(pair(7, 8));
                }
                (
                    tr("Custom Activity"),
                    tr(
                        "Shows a Rich Presence you make on your profile: a game, a stream, music, a show or a match, with two lines, times, pictures, a party and two buttons.",
                    ),
                    vec![
                        setting_card(theme, tr("Preview"), None, preview),
                        setting_card(
                            theme,
                            tr("Activity"),
                            Some(tr(
                                "It shows while Activity Privacy shares the game you play, before a game's own.",
                            )),
                            std::iter::once(field(1)).chain(what).collect(),
                        ),
                        setting_card(
                            theme,
                            tr("Lines"),
                            Some(tr(
                                "The two lines under the name, each opening a link if you like.",
                            )),
                            vec![pair(2, 3), pair(4, 5)],
                        ),
                        setting_card(theme, tr("Times"), None, times),
                        setting_card(
                            theme,
                            tr("Pictures"),
                            Some(tr(
                                "Paste each picture's link, such as https://i.imgur.com/abc123.png.",
                            )),
                            vec![pair(9, 10), pair(11, 12), field(0)],
                        ),
                        setting_card(theme, tr("Buttons"), None, vec![pair(13, 14), pair(15, 16)]),
                        setting_card(theme, tr("Party"), None, vec![pair(17, 18)]),
                    ],
                )
            }
            Extra::MusicPresence => {
                use backcord_core::extras::{LASTFM, LISTENBRAINZ, MusicPresence};
                let kept = prefs.music_presence_data.as_ref();
                let lastfm = kept.is_none_or(|data| data.service == LASTFM);
                let spotify_first = kept.is_none_or(|data| data.spotify_first);
                let text = |pick: fn(&MusicPresence) -> &str| kept.map(pick).unwrap_or_default();
                let mut account = vec![
                    choices_within(
                        theme,
                        &MUSIC_SERVICES,
                        usize::from(!lastfm),
                        CARD_CHOICES,
                        |at| {
                            pref(Pref::MusicPresenceService(if at == 0 {
                                LASTFM
                            } else {
                                LISTENBRAINZ
                            }))
                        },
                    ),
                    form::field(
                        theme,
                        "music-username",
                        tr("Username"),
                        text(|data| &data.username),
                    )
                    .padding([8.0, 10.0])
                    .on_input(|typed| pref(Pref::MusicPresenceText(0, typed)))
                    .into(),
                ];
                if lastfm {
                    account.push(
                        form::field(
                            theme,
                            "music-api-key",
                            tr("Last.fm API key"),
                            text(|data| &data.api_key),
                        )
                        .padding([8.0, 10.0])
                        .on_input(|typed| pref(Pref::MusicPresenceText(1, typed)))
                        .into(),
                    );
                }
                (
                    tr("Music Rich Presence"),
                    tr(
                        "Shows the song Last.fm or ListenBrainz says you're listening to as Listening on your profile, with its artist, album, cover and a button to it, gone once you stop.",
                    ),
                    vec![
                        setting_card(
                            theme,
                            tr("Account"),
                            Some(if lastfm {
                                tr(
                                    "Last.fm needs your username and an API key of yours, made at last.fm/api/account/create. It's asked every 20 seconds.",
                                )
                            } else {
                                tr(
                                    "ListenBrainz needs only your username. It's asked every 20 seconds.",
                                )
                            }),
                            account,
                        ),
                        switch(
                            tr("Spotify first"),
                            spotify_first,
                            Some(pref(Pref::MusicPresenceSpotifyFirst(!spotify_first))),
                        )
                        .description(tr(
                            "While your linked Spotify shares a song, that one shows instead.",
                        ))
                        .view(look),
                    ],
                )
            }
            Extra::BulkActions => {
                use backcord_core::application::{MassInput, MassKind};
                let bulk = |input: MassInput| Message::Settings(Event::Mass(input));
                let mut options: Vec<Element<'a, Message>> = Vec::new();
                match self.cx.state.mass_actions.as_ref() {
                    None => options.push(form::note(theme, tr("Loading…"))),
                    Some(dialog) => {
                        let on = prefs.bulk_actions.unwrap_or(false);
                        let idle = on && dialog.running.is_none();
                        if !on {
                            options
                                .push(form::note(theme, tr("Turn Bulk Actions on to use these.")));
                        }
                        if let Some(steps) = dialog.running {
                            options.push(form::note_in(
                                backcord_iced_kit::i18n::t(format!(
                                    "Working on {steps}: one a second, so Discord takes them all."
                                )),
                                theme.text,
                            ));
                        } else if let Some((done, failed)) = dialog.ended {
                            options.push(form::note_in(
                                backcord_iced_kit::i18n::t(format!(
                                    "Last time: {done} done, {failed} failed."
                                )),
                                theme.secondary,
                            ));
                        }
                        let run = |kind: MassKind, count: usize, label: String, again: String| {
                            let label = if dialog.confirm == Some(kind) {
                                again
                            } else {
                                label
                            };
                            action(
                                theme,
                                label,
                                Kind::Danger,
                                (idle && count > 0).then(|| bulk(MassInput::Run(kind))),
                            )
                            .into()
                        };
                        options.push(form::heading(theme, tr("DIRECT MESSAGES")));
                        let dms = dialog.dms.len();
                        options.push(run(
                            MassKind::CloseDms,
                            dms,
                            backcord_iced_kit::i18n::t(format!("Close all {dms} DMs")),
                            backcord_iced_kit::i18n::t(format!("Click again to close {dms} DMs")),
                        ));
                        self.wipe_dms(idle, &mut options);
                        options.push(form::heading(theme, tr("FRIEND REQUESTS")));
                        let requests = dialog.requests.len();
                        options.push(run(
                            MassKind::IgnoreRequests,
                            requests,
                            backcord_iced_kit::i18n::t(format!("Ignore all {requests} requests")),
                            backcord_iced_kit::i18n::t(format!(
                                "Click again to ignore {requests} requests"
                            )),
                        ));
                        options.push(form::heading(theme, tr("FRIENDS LIST")));
                        options.push(form::note(
                            theme,
                            tr("Save your friends to a file, or send friend requests to everyone a file lists, as from another account. Discord may ask for a captcha."),
                        ));
                        options.push(
                            row![
                                action(
                                    theme,
                                    tr("Export friends"),
                                    Kind::Plain,
                                    Some(Message::Settings(Event::ExportFriends)),
                                ),
                                action(
                                    theme,
                                    tr("Add friends from a file"),
                                    Kind::Plain,
                                    idle.then_some(Message::Settings(Event::ImportFriends)),
                                ),
                            ]
                            .spacing(8)
                            .into(),
                        );
                        if let Some(note) = &self.s.mass_note {
                            options.push(form::note_in(
                                backcord_iced_kit::i18n::t(note),
                                theme.secondary,
                            ));
                        }
                        options.push(form::heading(theme, tr("CLOSED DMS")));
                        options.push(form::note(
                            theme,
                            tr("Pick the zip Discord mails from Data & Privacy › Request all of my data: the DMs and groups it lists that aren't open here can be searched, or every message you wrote in them deleted, one DM at a time. Deleting can take hours."),
                        ));
                        options.push(
                            action(
                                theme,
                                tr("Read a data package"),
                                Kind::Plain,
                                idle.then_some(Message::Settings(Event::PickPackage)),
                            )
                            .into(),
                        );
                        if dialog
                            .package
                            .as_ref()
                            .is_some_and(|package| !package.is_empty())
                        {
                            options.push(
                                row![
                                    iced::widget::text_input(tr("Search them for…"), &dialog.query)
                                        .on_input(|typed| Message::Settings(Event::Mass(
                                            MassInput::Query(typed)
                                        )))
                                        .on_submit(bulk(MassInput::Search))
                                        .padding(8)
                                        .size(14),
                                    action(
                                        theme,
                                        if dialog.searching {
                                            tr("Searching…")
                                        } else {
                                            tr("Search")
                                        },
                                        Kind::Plain,
                                        (!dialog.searching && !dialog.query.trim().is_empty())
                                            .then(|| bulk(MassInput::Search)),
                                    ),
                                ]
                                .spacing(8)
                                .align_y(Alignment::Center)
                                .into(),
                            );
                            if !dialog.found.is_empty()
                                || (!dialog.searching && !dialog.query.is_empty())
                            {
                                options.push(form::note(
                                    theme,
                                    backcord_iced_kit::i18n::t(format!(
                                        "{} found",
                                        dialog.found.len()
                                    )),
                                ));
                            }
                            for hit in dialog.found.iter().take(200) {
                                let when = backcord_core::clock::timestamp(
                                    i64::try_from(hit.at / 1000).unwrap_or(0),
                                    'f',
                                );
                                let link = format!(
                                    "https://discord.com/channels/@me/{}/{}",
                                    hit.channel, hit.id
                                );
                                options.push(crate::widgets::press::key_button(
                                    format!("{}, {when}: {}", hit.author, hit.content),
                                    theme.accent,
                                    4.0,
                                    Some(Message::Settings(Event::CopyText(
                                        link.clone(),
                                        "Message link copied",
                                    ))),
                                    button(
                                        column![
                                            text(format!("{} · {when}", hit.author))
                                                .size(12)
                                                .color(theme.secondary),
                                            text(
                                                self.cx
                                                    .app
                                                    .written(None, &hit.content)
                                                    .into_owned()
                                            )
                                            .size(14)
                                            .color(theme.text),
                                        ]
                                        .spacing(2),
                                    )
                                    .padding(0)
                                    .on_press(Message::Settings(Event::CopyText(
                                        link,
                                        "Message link copied",
                                    )))
                                    .style(|_, _| iced::widget::button::Style::default()),
                                ));
                            }
                        }
                        if let Some(package) = &dialog.package {
                            let closed = package.len();
                            options.push(run(
                                MassKind::WipeDms,
                                closed,
                                backcord_iced_kit::i18n::t(format!(
                                    "Delete my messages in {closed} closed DMs"
                                )),
                                backcord_iced_kit::i18n::t(format!(
                                    "Click again to delete them in {closed} DMs"
                                )),
                            ));
                        }
                        options.push(form::heading(theme, tr("SERVERS")));
                        options.push(form::note(
                            theme,
                            tr("Tick the servers to leave. Those you own aren't listed."),
                        ));
                        let all = !dialog.servers.is_empty()
                            && dialog.picked.len() == dialog.servers.len();
                        options.push(
                            action(
                                theme,
                                if all {
                                    tr("Unselect All")
                                } else {
                                    tr("Select All")
                                },
                                Kind::Plain,
                                idle.then(|| bulk(MassInput::All(!all))),
                            )
                            .into(),
                        );
                        let mut rows = column![].spacing(8);
                        for (id, name) in &dialog.servers {
                            let ticked = dialog.picked.contains(id);
                            rows = rows.push(
                                crate::widgets::press::press(
                                    name.as_str(),
                                    crate::widgets::press::Role::Switch(ticked),
                                    theme.accent,
                                    idle.then(|| bulk(MassInput::Pick(id.clone()))),
                                )
                                .round(4.0, -1.0)
                                .wrap(
                                    button(
                                        row![
                                            look.checkbox(ticked, false),
                                            // Server Pruner: its figures under its name.
                                            column![text(name.clone()).size(14).color(theme.text)]
                                                .push(
                                                    crate::server_plugins::server_figures(
                                                        self.cx, id
                                                    )
                                                    .map(|figures| {
                                                        text(figures).size(12).color(theme.muted)
                                                    })
                                                )
                                                .width(Length::Fill)
                                        ]
                                        .spacing(10)
                                        .align_y(Alignment::Center),
                                    )
                                    .padding(0)
                                    .width(Length::Fill)
                                    .on_press_maybe(idle.then(|| bulk(MassInput::Pick(id.clone()))))
                                    .style(|_, _| iced::widget::button::Style::default()),
                                ),
                            );
                        }
                        options.push(rows.into());
                        let picked = dialog.picked.len();
                        options.push(run(
                            MassKind::LeaveServers,
                            picked,
                            backcord_iced_kit::i18n::t(format!("Leave {picked} servers")),
                            backcord_iced_kit::i18n::t(format!(
                                "Click again to leave {picked} servers"
                            )),
                        ));
                    }
                }
                (
                    tr("Bulk Actions"),
                    tr(
                        "Close every DM, ignore every friend request, or leave many servers at once. Discord gets them one a second, so it doesn't refuse them for coming too fast.",
                    ),
                    options,
                )
            }
            Extra::VirtualCamera => {
                let chosen = prefs.virtual_camera_file.clone();
                let mut options: Vec<Element<'a, Message>> = vec![form::note_in(
                    match &chosen {
                        Some(file) => backcord_iced_kit::i18n::t(format!("Sending: {file}")),
                        None => tr("No picture chosen yet.").to_owned(),
                    },
                    theme.text,
                )];
                options.push(
                    row![
                        action(
                            theme,
                            tr("Choose a picture or GIF"),
                            Kind::Plain,
                            Some(Message::Settings(Event::PickVirtualCamera)),
                        ),
                        action(
                            theme,
                            tr("Remove"),
                            Kind::Plain,
                            chosen
                                .is_some()
                                .then_some(Message::Settings(Event::VirtualCameraPicked(None))),
                        ),
                    ]
                    .spacing(8)
                    .into(),
                );
                (
                    tr("Virtual Camera"),
                    tr(
                        "A picture or an animated GIF sent in place of your camera. Turn your camera off and on again in a call for a new choice to show.",
                    ),
                    options,
                )
            }
            Extra::HideServers => {
                let folder = prefs.hidden_servers_folder.unwrap_or(false);
                let mut options = vec![
                    switch(
                        tr("Hidden servers folder"),
                        folder,
                        Some(pref(Pref::HiddenServersFolder(!folder))),
                    )
                    .description(tr("The hidden servers show in a folder of their own at the end of the server list."))
                    .view(look),
                    form::heading(theme, tr("HIDDEN SERVERS")),
                ];
                options.extend(self.server_list(
                    &prefs.hidden_servers,
                    tr("Show"),
                    Pref::ShowServer,
                    tr("No server is hidden. Hide one from its menu in the server list."),
                ));
                (
                    tr("Hide Servers"),
                    tr(
                        "Hidden servers leave the server list and the quick switcher. Show one again here.",
                    ),
                    options,
                )
            }
            Extra::ServerPinner => {
                let mut options = vec![form::heading(theme, tr("PINNED SERVERS"))];
                options.extend(self.server_list(
                    &prefs.pinned_servers,
                    tr("Unpin"),
                    Pref::UnpinServer,
                    tr("No server is pinned. Pin one from its menu in the server list."),
                ));
                (
                    tr("Server Pinner"),
                    tr("Pinned servers stay at the top of the server list, in the order pinned."),
                    options,
                )
            }
            Extra::UnreadCountBadge => {
                let muted = prefs.unread_count_muted.unwrap_or(false);
                (
                    tr("Unread Count Badge"),
                    tr("Shows how many messages are unread beside each channel, up to 50+."),
                    vec![
                        switch(
                            tr("Count in muted servers"),
                            muted,
                            Some(pref(Pref::UnreadCountMuted(!muted))),
                        )
                        .description(tr("Muted channels never show a count; muted servers' channels do only with this on."))
                        .view(look),
                    ],
                )
            }
            Extra::VoiceWatch => {
                let mut options: Vec<Element<'a, Message>> = Vec::new();
                if !prefs.voice_watch.unwrap_or(false) {
                    options.push(form::note(theme, tr("Turn Voice Watch on to use this.")));
                }
                options.push(form::heading(theme, tr("LIVE NOW")));
                let state = &self.cx.state;
                let server_of = |room: &str| -> String {
                    let guild = backcord_core::discord::parse_room(room).map(|(guild, _)| guild);
                    state
                        .servers
                        .iter()
                        .find(|server| backcord_core::discord::parse_server(&server.id) == guild)
                        .map(|server| server.name.clone())
                        .unwrap_or_default()
                };
                let mut live = 0;
                for room in state.rooms.iter().filter(|room| room.voice && !room.direct) {
                    for person in room
                        .people
                        .iter()
                        .filter(|person| person.streaming || person.video)
                    {
                        live += 1;
                        let what = match (person.streaming, person.video) {
                            (true, true) => tr("Live and on camera"),
                            (true, false) => tr("Live"),
                            _ => tr("On camera"),
                        };
                        options.push(crate::widgets::press::key_button(
                            format!("{} · {what} · {}", person.name, room.name),
                            theme.accent,
                            4.0,
                            Some(Message::Settings(Event::OpenRoom(room.id.clone()))),
                            button(
                                text(format!(
                                    "{} · {what} · {} · {}",
                                    person.name,
                                    room.name,
                                    server_of(&room.id)
                                ))
                                .size(14)
                                .color(theme.text),
                            )
                            .padding(0)
                            .on_press(Message::Settings(Event::OpenRoom(room.id.clone())))
                            .style(|_, _| iced::widget::button::Style::default()),
                        ));
                    }
                }
                if live == 0 {
                    options.push(form::note(
                        theme,
                        tr("Nobody is live or on camera in your servers."),
                    ));
                }
                options.push(form::heading(theme, tr("VOICE LOG")));
                if state.voice_log.is_empty() {
                    options.push(form::note(
                        theme,
                        tr("Nothing yet: changes are noted from when Voice Watch is on."),
                    ));
                }
                for entry in state.voice_log.iter().take(200) {
                    let when = backcord_core::clock::timestamp(
                        i64::try_from(entry.at / 1000).unwrap_or(0),
                        'T',
                    );
                    let place = if entry.server.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", entry.server)
                    };
                    options.push(
                        text(format!(
                            "{when}  {}{place}",
                            backcord_iced_kit::i18n::t(entry.words())
                        ))
                        .size(13)
                        .color(theme.secondary)
                        .into(),
                    );
                }
                (
                    tr("Voice Watch"),
                    tr(
                        "Who is live or on camera in your servers right now, and what everyone did in voice, newest first.",
                    ),
                    options,
                )
            }
            Extra::BadgeFarmer => (
                tr("BadgeFarmer"),
                tr(
                    "Discord's Game Time and Game Variety badges: shows games as played with the heartbeats Discord counts, claims unused games for Variety, and shows your progress on all three activity badges.",
                ),
                self.badge_farm_options(),
            ),
            Extra::Questify => (
                tr("Questify"),
                tr(
                    "Enhances Quests: a Quests button with the count of unclaimed Quests, notifications of new and completed Quests, tile colours, sorting by status, ignored Quests and auto-enroll.",
                ),
                self.questify_options(),
            ),
            Extra::RelationshipNotifier => {
                let switches = relationship_switches(prefs);
                (
                    tr("Relationship Notifier"),
                    tr(
                        "Tells you when a friend removes you, a friend request ends, or you're removed from a group DM or a server, and lists it in the inbox's Friend Alerts.",
                    ),
                    RELATIONSHIP_KINDS
                        .into_iter()
                        .zip(switches)
                        .enumerate()
                        .map(|(index, ((name, description), on))| {
                            switch(tr(name), on, Some(pref(Pref::RelationshipKind(index, !on))))
                                .description(tr(description))
                                .view(look)
                        })
                        .collect(),
                )
            }
        };
        let sunken = theme.sidebar;
        let settings = container(column(options).spacing(12))
            .padding(16)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(sunken, 8));
        // A long list of settings scrolls in a window too short for it.
        let settings = container(crate::widgets::scroll_view(settings))
            .max_height((look.window.height - 240.0).max(160.0));
        let body = column![
            row![
                text(name)
                    .size(20)
                    .font(BOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                look.icon_button(Icon::X, tr("Close"), show(None))
                    .size(32.0, 18)
            ]
            .align_y(Alignment::Center),
            text(description)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
            text(tr("Settings")).size(16).font(BOLD).color(theme.text),
            settings,
        ]
        .spacing(12)
        .padding(24)
        .width(DIALOG);
        let ground = theme.panel;
        let edge = theme.edge;
        let card = container(body).style(move |_| {
            crate::style::rounded(ground, 12)
                .border(iced::Border {
                    color: edge,
                    width: 1.0,
                    radius: 12.0.into(),
                })
                .shadow(crate::style::raised_shadow())
        });
        opaque(stack![
            backcord_iced_kit::controls::dimmed(show(None), crate::sheet::DIM),
            container(opaque(card))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::{Pref, plugin_found, plugin_keyed, plugin_named};
    use crate::settings::PluginFilter;

    #[test]
    fn plugins_are_found_by_name_or_what_they_do_whatever_the_case() {
        let (name, does) = ("Coda di invio", "Quando Discord chiede di rallentare");
        assert!(plugin_found("", name, does), "an empty search finds all");
        assert!(plugin_found("  CODA ", name, does));
        assert!(plugin_found("rallentare", name, does));
        assert!(!plugin_found("nitro", name, does));
        assert!(!plugin_found("\0", name, does), "no words, no plugin");
    }

    #[test]
    fn plugins_are_found_by_words_in_any_order_accents_and_english_names() {
        let (name, does) = ("Città in evidenza", "Mostra però l'ora");
        assert!(plugin_found("evidenza citta", name, does));
        assert!(plugin_found("pero l'ora", name, does));
        assert!(!plugin_named("ora", name), "found by what it does");
        assert!(!plugin_found("citta nitro", name, does), "every word");
        assert!(plugin_keyed("fake nitro", &Pref::FakeNitro(true)));
        assert!(!plugin_keyed("true love", &Pref::FakeNitro(true)));
        assert!(!plugin_keyed("true", &Pref::FakeNitro(true)));
        assert!(!plugin_keyed("on", &Pref::FakeNitro(true)), "too short");
    }

    #[test]
    fn the_filter_shows_those_on_or_those_off() {
        for (filter, on, off) in [
            (PluginFilter::All, true, true),
            (PluginFilter::On, true, false),
            (PluginFilter::Off, false, true),
        ] {
            assert_eq!((filter.shows(true), filter.shows(false)), (on, off));
        }
    }
}
