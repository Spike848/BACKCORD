//! Plugins (extra features): a search over them, then a card for each, two
//! to a row, with its name, an info button that shows what it does, a gear
//! for those with settings and its switch. The gear opens the feature's settings in a dialog over
//! Settings, which Escape, Close or a click outside closes.

use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, opaque, row, stack, text},
};

use super::batches::Batch;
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

mod cards;
mod dialogs;
mod page;

// With a variant for each batch of plug-ins, which holds one of them
// (`plugin_batches.rs`).
plugin_batches! { with_batches plugins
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
    /// Birthdays (`birthdays.rs`).
    Birthdays,
    /// Status Alerts' and Local Edits' settings (`localedit.rs`).
    StatusAlerts,
    LocalEdits,
    /// A look plug-in (`look_plugins.rs`).
    Look(super::look_plugins::Look),
    /// A tool's settings (`tool_plugins.rs`).
    Tool(super::tool_plugins::Tool),
    /// Solo media's or Solo testo's settings (`purge_plugins.rs`).
    AutoPurge(backcord_core::auto_purge::PurgeMode),
    /// A status or rich presence plug-in (`presence_plugins.rs`).
    Presence(super::presence_plugins::Plugin),
}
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
        prefs.message_peek.unwrap_or(false)
            || prefs.ghosted.unwrap_or(false)
            || super::inbox_to_do_page::is_on(prefs, super::inbox_to_do_page::InboxToDo::Waiting),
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

/// Plugins' search as each card is held against it: made ready once for all
/// of them.
struct Sought {
    typed: String,
    /// In small letters, without the spaces around it.
    lower: String,
    /// Its words without accents, and those without the spaces between.
    words: String,
    key: String,
}

thread_local! {
    /// The search as last typed, for the cards of the views that follow.
    static SOUGHT: std::cell::RefCell<Option<std::rc::Rc<Sought>>> =
        const { std::cell::RefCell::new(None) };
}

impl Sought {
    fn new(typed: &str) -> Self {
        let words = backcord_core::name_search::fold(typed);
        Self {
            typed: typed.to_owned(),
            lower: typed.trim().to_lowercase(),
            key: words.replace(' ', ""),
            words,
        }
    }

    /// `typed` made ready, or as it was for the card before.
    fn of(typed: &str) -> std::rc::Rc<Self> {
        SOUGHT.with_borrow_mut(|last| match last {
            Some(last) if last.typed == typed => last.clone(),
            _ => last.insert(std::rc::Rc::new(Self::new(typed))).clone(),
        })
    }

    /// Whether it finds a plugin, by its name or what it does, as shown;
    /// every plugin for an empty one.
    fn finds(&self, name: &str, description: &str) -> bool {
        self.lower.is_empty() || self.names(name) || self.tells(description)
    }

    /// Whether it finds a plugin by its name: every word of it there, in any
    /// order, whatever the case and the accents.
    fn names(&self, name: &str) -> bool {
        within(&name.to_lowercase(), &self.lower)
            || (!self.words.is_empty() && {
                let name = backcord_core::name_search::fold(name);
                self.words.split(' ').all(|word| name.contains(word))
            })
    }

    /// Whether it's in what a plugin does.
    fn tells(&self, description: &str) -> bool {
        within(&description.to_lowercase(), &self.lower)
            || within(&backcord_core::name_search::fold(description), &self.words)
    }

    /// Whether it's a plugin's English name, as its switch `flip` is called
    /// in the code (`FakeNitro` for "fake nitro"): someone who read of it in
    /// English finds it in any language.
    fn keys(&self, flip: &Pref) -> bool {
        self.key.len() > 3
            && format!("{flip:?}")
                .to_lowercase()
                .split(|letter: char| !letter.is_alphanumeric())
                .any(|part| {
                    !matches!(part, "true" | "false" | "setting") && part.contains(&self.key)
                })
    }
}

fn within(text: &str, words: &str) -> bool {
    !words.is_empty() && text.contains(words)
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
            | Pref::MediaWall(..)
            | Pref::MissedPanel(..)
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
            Pref::Tools(super::tool_plugins::Setting::On(tool, _)) => tool.group(),
            Pref::AutoPurge(super::purge_plugins::Setting::On(..)) => PluginGroup::Reading,
            Pref::Presence(super::presence_plugins::Setting::On(plugin, _)) => plugin.group(),
            _ => return super::batches::group(flip),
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
    /// What it does, the page it's at home on and the key of its section in
    /// Plugins, for Settings' search.
    pub about: String,
    pub home: Option<crate::settings::Section>,
    pub group: &'static str,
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

/// The switches of the plugin cards `lay_out` lays out, in their order.
/// Plugins is the one list of them, so a card added there is in the
/// command palette too.
pub fn list_plugins(lay_out: impl FnOnce()) -> Vec<PluginSwitch> {
    LISTED.set(Some(Vec::new()));
    lay_out();
    LISTED.take().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use backcord_core::name_search::fold;

    use super::{PluginSwitch, Pref, Sought, within};
    use crate::settings::PluginFilter;

    fn plugin_found(query: &str, name: &str, description: &str) -> bool {
        Sought::of(query).finds(name, description)
    }

    fn plugin_named(query: &str, name: &str) -> bool {
        Sought::of(query).names(name)
    }

    fn plugin_keyed(query: &str, flip: &Pref) -> bool {
        Sought::of(query).keys(flip)
    }

    /// Whether the search found `card` by its name, and at all, as it was
    /// worked out when each card folded the search again.
    fn once(query: &str, card: &PluginSwitch) -> (bool, bool) {
        let named = |name: &str| {
            let words = fold(query);
            let folded = fold(name);
            within(&name.to_lowercase(), &query.trim().to_lowercase())
                || (!words.is_empty() && words.split(' ').all(|word| folded.contains(word)))
        };
        let keyed = || {
            let mut words = fold(query);
            words.retain(|letter| letter != ' ');
            words.len() > 3
                && format!("{:?}", card.flip)
                    .to_lowercase()
                    .split(|letter: char| !letter.is_alphanumeric())
                    .any(|part| {
                        !matches!(part, "true" | "false" | "setting") && part.contains(&words)
                    })
        };
        let by_name = named(&card.name) || keyed();
        let found = by_name
            || query.trim().is_empty()
            || named(&card.name)
            || within(&card.about.to_lowercase(), &query.trim().to_lowercase())
            || within(&fold(&card.about), &fold(query));
        (by_name, found)
    }

    /// The same as a card works it out now.
    fn now(query: &str, card: &PluginSwitch) -> (bool, bool) {
        let sought = Sought::of(query);
        let by_name = sought.names(&card.name) || sought.keys(&card.flip);
        let found = by_name || sought.lower.is_empty() || sought.tells(&card.about);
        (by_name, found)
    }

    /// The search made ready once finds every card it found folded again for
    /// each, by its name or by what it does.
    #[test]
    fn the_search_made_ready_once_finds_the_same_cards() {
        let (app, _folder) = crate::tests::preview();
        let cards = crate::settings::plugin_switches(app.ctx());
        assert!(cards.len() > 100);
        for query in [
            "nitro",
            "  FAKE  nitro ",
            "messages",
            "città però",
            "voice call",
            "a",
            "true",
            "setting",
            "zzzz",
            "\0",
            "'",
            "è",
        ] {
            for card in &cards {
                assert_eq!(
                    now(query, card),
                    once(query, card),
                    "{query:?}: {}",
                    card.name
                );
            }
        }
    }

    /// What a search costs over every card at each view, folded for each card
    /// as it was and once as it is.
    #[test]
    #[ignore = "measures what Plugins' search costs; run it by name with --ignored --nocapture"]
    fn plugin_search_cost() {
        let (app, _folder) = crate::tests::preview();
        let cards = crate::settings::plugin_switches(app.ctx());
        for query in ["zzzz", "voice call", "nitro"] {
            let median = |held: fn(&str, &PluginSwitch) -> (bool, bool)| {
                let mut times: Vec<_> = (0..60)
                    .map(|_| {
                        let started = std::time::Instant::now();
                        for card in &cards {
                            std::hint::black_box(held(query, card));
                        }
                        started.elapsed()
                    })
                    .collect();
                times.sort();
                times[times.len() / 2]
            };
            println!(
                "{query:?} over {} cards (median): each {:?}, once {:?}",
                cards.len(),
                median(once),
                median(now)
            );
        }
    }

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
