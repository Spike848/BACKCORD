//! Extra features: a card for each, two to
//! a row, with its name, what it does, a gear for those with settings and
//! its switch. The gear opens the feature's settings in a dialog over
//! Settings, which Escape, Close or a click outside closes.

use iced::{
    Alignment, Element, Length,
    widget::{Space, button, column, container, opaque, row, stack, text},
};

use super::{Pref, pref};
use crate::settings::{Event, Page};
use crate::{
    app::Message,
    controls::{choices, choices_within},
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
    MessageLogger,
    SilentTyping,
    ViewIcons,
    StreamProof,
    RelationshipNotifier,
    FakeNitro,
    BadgeSpoofer,
    AutoDelete,
    AutoBump,
    AutoVoiceStatus,
    CustomActivity,
}

/// Message Logger's space for files, as `message_log::FILE_BUDGETS_MB`.
const LOG_SPACES: [&str; 5] = ["100 MB", "250 MB", "500 MB", "1 GB", "2 GB"];

/// Hands Discord's side the Custom Activity: none while it's off.
pub fn custom_activity(prefs: &crate::layout::Prefs) {
    let on = prefs.custom_activity.unwrap_or(false);
    backcord_core::extras::set_custom_activity(prefs.custom_activity_data.clone().filter(|_| on));
}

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
const DEPTHS: [&str; 3] = ["Low level", "Medium level", "High level"];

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
    backcord_core::extras::set_auto_delete(after);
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
                last_ms: prefs.auto_bump_last,
            }),
    );
}

/// Fake Nitro's emoji sizes, as `backcord_core::fake_nitro::SIZES` has them.
const FAKE_NITRO_SIZES: [&str; 6] = ["32", "48", "64", "96", "128", "160"];

/// Hands Discord's side the platform Emulate Platforms says this account
/// is on, which its next identify sends.
pub fn emulate_platform(prefs: &crate::layout::Prefs) {
    use backcord_core::discord::{Emulated, EmulationDepth};
    let platform = prefs
        .emulated_platform
        .and_then(|index| index.checked_sub(1))
        .and_then(|index| Emulated::ALL.get(index).copied());
    let depth = match prefs.emulation_depth.unwrap_or(0) {
        0 => EmulationDepth::Low,
        1 => EmulationDepth::Medium,
        _ => EmulationDepth::High,
    };
    backcord_core::discord::set_emulation(platform, depth);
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

/// Badge Spoofer's Nitro levels and boost levels, each "None" first, in the
/// two rows its dialog shows each in.
const LEVEL_ROWS: [[usize; 5]; 2] = [[0, 1, 2, 3, 4], [5, 6, 7, 8, 9]];

/// A choice of none or one of `list`, by their labels, in [`LEVEL_ROWS`]'
/// rows: 0 for none, else the one after it.
fn level_rows<'a>(
    theme: &crate::theme::Theme,
    list: &[backcord_core::badge_spoofer::Spoofable],
    chosen: usize,
    choose: fn(usize) -> Pref,
) -> Vec<Element<'a, Message>> {
    let tr = backcord_iced_kit::i18n::tr;
    let label = |index: usize| match index.checked_sub(1) {
        None => tr("None"),
        Some(index) => list.get(index).map_or("", |badge| tr(badge.label)),
    };
    LEVEL_ROWS
        .iter()
        .map(|indices| {
            let indices = *indices;
            let current = indices
                .iter()
                .position(|index| *index == chosen)
                .unwrap_or(usize::MAX);
            choices_within(theme, &indices.map(label), current, 480.0, move |at| {
                pref(choose(indices[at]))
            })
        })
        .collect()
}

fn show(extra: Option<Extra>) -> Message {
    Message::Settings(Event::Extra(extra))
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn extras_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let roles = prefs.clickable_roles.unwrap_or(true);
        let permissions = prefs.permissions_viewer.unwrap_or(true);
        let icons = prefs.view_icons.unwrap_or(true);
        let proof = prefs.stream_proof.unwrap_or(true);
        let logger = prefs.message_logger.unwrap_or(true);
        let split_long = prefs.split_long_messages.unwrap_or(true);
        let silent = !prefs.share_typing.unwrap_or(false);
        let no_ptt = prefs.no_push_to_talk.unwrap_or(true);
        let platforms = prefs.platform_indicators.unwrap_or(true);
        let anti_disconnect = prefs.anti_disconnect.unwrap_or(false);
        let rejoin_voice = prefs.rejoin_voice.unwrap_or(true);
        let follow = prefs.follow_voice.unwrap_or(true);
        let auto_unmute = prefs.auto_unmute.unwrap_or(false);
        let auto_status = prefs.auto_voice_status.unwrap_or(false);
        let custom_activity = prefs.custom_activity.unwrap_or(false);
        let keep_nickname = prefs.keep_nickname.unwrap_or(false);
        let anti_group_call = prefs.anti_group_call.unwrap_or(false);
        let room_mode = prefs.room_mode.unwrap_or(false);
        let auto_delete = prefs.auto_delete.unwrap_or(false);
        let auto_bump = prefs.auto_bump.unwrap_or(false);
        let message_links = prefs.message_link_previews.unwrap_or(true);
        let web_videos = crate::web_video::enabled(prefs);
        let hidden = prefs.show_hidden_channels;
        let relationships = prefs.relationship_notifier.unwrap_or(true);
        let fake_nitro = prefs.fake_nitro.unwrap_or(false);
        let badge_spoofer = prefs.badge_spoofer.unwrap_or(false);
        let cards = vec![
            self.plugin(
                tr("Emulate Platforms"),
                tr("Shows the platforms people are online on beside their names, coloured by their status, and chooses the platform Discord sees you on."),
                platforms,
                Pref::PlatformIndicators(!platforms),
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
                tr("Split Long Messages"),
                tr("Sends a message longer than Discord allows (2,000 characters, 4,000 with Nitro) as several, cut at line ends and spaces, keeping code blocks whole."),
                split_long,
                Pref::SplitLongMessages(!split_long),
                None,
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
                tr("Badge Spoofer"),
                tr("Shows the Discord badges you choose on your own profile, as if you had them. Only you see them, in BACKCORD on this computer: nothing is sent to Discord."),
                badge_spoofer,
                Pref::BadgeSpoofer(!badge_spoofer),
                Some(Extra::BadgeSpoofer),
            ),
        ];
        let mut grid = column![].spacing(12);
        let mut cards = cards.into_iter();
        while let Some(first) = cards.next() {
            let second = cards
                .next()
                .unwrap_or_else(|| Space::new().width(Length::Fill).into());
            grid = grid.push(row![first, second].spacing(12));
        }
        form::page([form::title(theme, tr("Extra Features")), grid.into()])
    }

    /// A feature's card: its name, its gear when it has settings and its
    /// switch on top, what it does under them.
    fn plugin(
        self,
        name: &'a str,
        description: &'a str,
        on: bool,
        flip: Pref,
        settings: Option<Extra>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut top = row![
            text(name)
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .width(Length::Fill)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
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
        container(
            column![
                top,
                text(description)
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill)
            ]
            .spacing(10),
        )
        .padding(16)
        .width(Length::Fill)
        .height(132)
        .style(move |_| crate::style::rounded(ground, 8))
        .into()
    }

    /// A feature's settings, in a dialog over Settings: its name and Close,
    /// what it does, and its settings on a sunken ground.
    pub(in crate::settings) fn extra_dialog(self, extra: Extra) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let (name, description, options): (&str, &str, Vec<Element<'a, Message>>) = match extra {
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
                options.push(form::heading(theme, tr("EMULATION LEVEL")));
                options.push(form::note(
                    theme,
                    tr("Low: device and locale. Medium: also the version and release channel. High: also the user agent and client build."),
                ));
                options.push(choices(
                    theme,
                    &DEPTHS.map(tr),
                    prefs.emulation_depth.unwrap_or(0),
                    |index| pref(Pref::EmulationDepth(index)),
                ));
                (
                    tr("Emulate Platforms"),
                    tr(
                        "Shows the platforms people are online on beside their names, coloured by their status, and chooses the platform Discord sees you on.",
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
            Extra::StreamProof => {
                let blackout = prefs.stream_proof_blackout.unwrap_or(false);
                let blur = prefs.stream_proof_blur.unwrap_or(true);
                let auto = prefs.stream_proof_auto.unwrap_or(true);
                (
                    tr("Stream Proof"),
                    tr("Hides messages on your screen while you stream, until you show one. Turn it on and off with its button."),
                    vec![
                        form::heading(theme, tr("BUTTON LOCATION")),
                        choices_within(
                            theme,
                            &LOCATIONS.map(tr),
                            prefs.stream_proof_location.unwrap_or(DEFAULT_LOCATION),
                            480.0,
                            |index| pref(Pref::StreamProofLocation(index)),
                        ),
                        switch(tr("Blackout Stream"), blackout, Some(pref(Pref::StreamProofBlackout(!blackout))))
                            .description(tr("While it's on, screen shares and captures show BACKCORD's window black, on Windows."))
                            .view(look),
                        switch(tr("Local Blur"), blur, Some(pref(Pref::StreamProofBlur(!blur))))
                            .description(tr("While it's on, messages hide on your own screen until you show one."))
                            .view(look),
                        switch(tr("Auto Stream Proof"), auto, Some(pref(Pref::StreamProofAuto(!auto))))
                            .description(tr("Turns it on when you start streaming, and off when you stop."))
                            .view(look),
                    ],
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
                                    theme.danger,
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
                let tick = |index: usize| -> Element<'a, Message> {
                    let ticked = settings.has(index);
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
                    .style(|_, _| iced::widget::button::Style::default())
                    .into()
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
                let houses = [tr("None")]
                    .into_iter()
                    .chain(HOUSES.iter().map(|house| tr(house.label)))
                    .collect::<Vec<_>>();
                options.push(choices(
                    theme,
                    &houses,
                    usize::from(settings.house),
                    |index| pref(Pref::SpoofedHouse(index)),
                ));
                options.push(form::heading(theme, tr("NITRO")));
                options.extend(level_rows(
                    theme,
                    &NITRO,
                    usize::from(settings.nitro),
                    Pref::SpoofedNitro,
                ));
                options.push(form::heading(theme, tr("SERVER BOOSTER")));
                options.extend(level_rows(
                    theme,
                    &BOOSTS,
                    usize::from(settings.boost),
                    Pref::SpoofedBoost,
                ));
                options.push(
                    switch(
                        tr("Show my real badges too"),
                        settings.keep_real,
                        Some(pref(Pref::SpoofRealBadges(!settings.keep_real))),
                    )
                    .description(tr("The badges your profile really has stay beside those chosen. A chosen house, Nitro or boost badge takes the place of your own."))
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
                    .color(if left < 0 { theme.danger } else { theme.muted })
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
        let settings =
            container(crate::widgets::scroll_view(settings).style(crate::style::scrollbar(theme)))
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
