//! Settings' pages of switches and choices: My account, Messages,
//! Notifications, Sounds, Advanced, About, Discord and Game Activity; and
//! what their preferences do when changed.

use backcord_core::{application::Action, sounds::Sound};
use iced::Element;

use super::{Event, Page, Settings};
use crate::{
    app::Message,
    ctx::{Cx, Pref as Shown, Request},
    form::switch,
    layout::Animate,
};

mod about;
mod account;
pub(super) use account::BLOCKED_STEP;
pub mod account_security;
pub use account_security::SecurityEvent;
mod account_status;
mod advanced;
mod devices;
mod discord;
pub use discord::blocked_pictures;
mod extras;
pub use extras::{
    AUTO_STATUS_FIELD, Extra, auto_bump, auto_delete, auto_voice_status, custom_activity,
    emulate_platform, fake_nitro, relationship_notifier,
};
mod clip_editor;
pub use clip_editor::{ClipEditor, EditorEvent};
mod clips;
mod data_privacy;
pub use clips::ClipsEvent;
pub(super) use clips::list as clips_list;
pub use data_privacy::DataEvent;
mod games;
mod inventory;
pub(super) use inventory::{BOOST_SEARCH, gift_link, typed_code};
mod language;
pub use language::{Translation, language};
mod overlay;
pub use overlay::OverlayEvent;
mod linked;
pub use linked::app_pictures;
mod messages;
mod notifications;
mod privacy;
pub use privacy::PrivacyEvent;
mod security;
pub use security::network;

/// The choices of Messages' animations, of the date's order, of the sound
/// set and of the text's size, in the order they show.
const ANIMATES: [Animate; 3] = [Animate::Focused, Animate::Always, Animate::Never];

/// A preference changed, by a switch, a choice or a slider (with whether
/// the slider was let go, when it's kept).
#[derive(Clone, Debug)]
pub enum Pref {
    TwelveHour(bool),
    Seconds(bool),
    DateFormat(usize),
    TextSize(usize),
    Animate(usize),
    LinkPreviews(bool),
    /// The composer's spellcheck, and a language it checks, or no longer.
    Spellcheck(bool),
    SpellcheckLanguage(backcord_core::spelling::Language, bool),
    Reactions(bool),
    Compact(bool),
    Spoilers(usize),
    OfficialStyle(usize),
    CollapseLong(bool),
    BoostGems(bool),
    ShareTyping(bool),
    ReplyPing(bool),
    StripTracking(bool),
    Notifications(bool),
    /// Friend Gaming Activity.
    FriendGames(bool),
    /// New Server Settings, as chosen now.
    NewServers(backcord_core::extras::NewServerSettings),
    /// In-app notifications, Focus Mode and Game Mode.
    InAppNotifications(bool),
    /// The taskbar's unread badge and its flashing.
    UnreadBadge(bool),
    TaskbarFlashing(bool),
    FocusMode(bool),
    GameMode(bool),
    /// Leave a call when alone, by its place in [`LEAVE_ALONE`].
    LeaveAlone(usize),
    /// Disable All Notification Sounds.
    DisableAllSounds(bool),
    /// Which reactions to this account's messages notify it, as Discord
    /// keeps it: 0 all, 1 only in DMs, 2 never.
    ReactionNotifications(u8),
    /// A preset of sounds chosen: 0 Discord's, then those made.
    SoundPreset(usize),
    NewPreset,
    DeletePreset,
    PresetName(String),
    SoundVolume(u32, bool),
    EachSound(usize, u32, bool),
    PlaySound(usize),
    /// The file chosen for a sound, by its place in `Sound::ALL`, let go:
    /// it plays Discord's again.
    ClearSound(usize),
    GpuRendering(bool),
    GpuEncoding(bool),
    CloseToTray(bool),
    MultipleWindows(bool),
    /// Allow discord.com to open links in BACKCORD.
    DiscordPages(bool),
    DeveloperMode(bool),
    /// The bytes the pictures kept on disk may take, from
    /// `backcord_core::media_cache::BUDGETS`.
    MediaBudget(u64),
    /// Delete the pictures kept on disk.
    ClearMedia,
    ShowHiddenChannels(bool),
    SyncReads(bool),
    HideBlocked(bool),
    CheckUpdates(bool),
    Nightlies(bool),
    StartOnSignIn(bool),
    SystemTitleBar(bool),
    PhoenixAnimations(bool),
    FlamingButtons(bool),
    NeonIcons(bool),
    /// Neon icons and text's strength, and whether the slider was let go.
    NeonIconsGlow(u32, bool),
    AvatarNeon(bool),
    /// Avatar neon in the theme's accent alone, or the avatar's colours.
    AvatarNeonMono(bool),
    /// Avatar neon's own strength, and whether the slider was let go.
    AvatarNeonGlow(u32, bool),
    /// Avatar neon's colour in Monochrome; none for the theme's accent.
    AvatarNeonColour(Option<u32>),
    /// Neon icons and text in one colour, or each icon's own.
    NeonIconsMono(bool),
    /// Neon icons and text's one colour; none for the theme's accent.
    NeonIconsColour(Option<u32>),
    /// A neon colour's hex field as typed: Avatar neon's (true) or Neon
    /// icons and text's; taken once it's a colour.
    NeonHex(bool, String),
    AvatarGlow(bool),
    /// The interface's language, by its place in `i18n::Language::ALL`.
    Language(usize),
    /// Language's Translate Messages.
    Translation(Translation),
    /// The neon glow's slider, 0 to 100, and whether it's let go of.
    NeonGlow(u32, bool),
    /// The corners' roundness slider, 0 to 200, and whether let go of.
    Corners(u32, bool),
    /// Circles' and pills' roundness, 0 to 100, and whether let go of.
    Round(u32, bool),
    /// The window's corners in pixels, 0 to 8, and whether let go of.
    WindowCorners(u32, bool),
    /// The Dynamic Island: on, its style (0 glass, 1 OLED), its sliders
    /// (and whether let go of), its glow's and text's colours.
    Island(bool),
    IslandStyle(usize),
    IslandOpacity(u32, bool),
    IslandGlow(u32, bool),
    IslandSpeed(u32, bool),
    IslandRadius(u32, bool),
    IslandBorder(u32, bool),
    IslandColor(Option<u32>),
    IslandInk(Option<u32>),
    HideOthersTyping(bool),
    NoPushToTalk(bool),
    MessageLogger(bool),
    SplitLongMessages(bool),
    MessageLoggerOwn(bool),
    /// One of Message Logger's log's settings.
    MessageLog(crate::message_log::Setting),
    PlatformIndicators(bool),
    EmulatedPlatform(usize),
    EmulationDepth(usize),
    AntiDisconnect(bool),
    RejoinVoice(bool),
    FollowVoice(bool),
    AutoUnmute(bool),
    KeepNickname(bool),
    AntiGroupCall(bool),
    RoomMode(bool),
    AutoDelete(bool),
    /// How long after sending Auto Delete deletes, by its place in its
    /// dialog's times.
    AutoDeleteAfter(usize),
    /// Auto-bump turned on or off, and its channel's id written.
    AutoBump(bool),
    AutoBumpChannel(String),
    /// Auto Voice Status turned on or off, and its status written.
    AutoVoiceStatus(bool),
    AutoVoiceStatusText(String),
    AutoVoiceStatusPlain(String),
    AutoVoiceStatusLearn(bool),
    AutoVoiceStatusExcluded(String),
    /// Custom Activity turned on or off, one of its texts written (by its
    /// place in `extras::ACTIVITY_FIELDS`), its type and its times chosen.
    CustomActivity(bool),
    CustomActivityText(usize, String),
    CustomActivityKind(u8),
    CustomActivityTimes(u8),
    MessageLinkPreviews(bool),
    /// Play videos in messages turned on or off.
    WebVideos(bool),
    RelationshipNotifier(bool),
    /// One of Relationship Notifier's removals, by its place in its dialog.
    RelationshipKind(usize, bool),
    FakeNitro(bool),
    /// The size Fake Nitro's emoji links ask for, by its place in
    /// `backcord_core::fake_nitro::SIZES`.
    FakeNitroSize(usize),
    FakeNitroMasked(bool),
    FakeNitroReceived(bool),
    BadgeSpoofer(bool),
    /// A badge of `backcord_core::badge_spoofer::BADGES` ticked or not, by
    /// its place.
    SpoofedBadge(usize, bool),
    /// The house, Nitro level and boost level Badge Spoofer shows: none for
    /// 0, else the one after it in their lists.
    SpoofedHouse(usize),
    SpoofedNitro(usize),
    SpoofedBoost(usize),
    SpoofRealBadges(bool),
    ProxyOn(bool),
    Proxy(String),
    Dns(usize),
    DnsCustom(String),
    ClickableRoles(bool),
    PermissionsViewer(bool),
    ViewIcons(bool),
    IconFormat(usize),
    IconSize(usize),
    StreamProof(bool),
    StreamProofLocation(usize),
    StreamProofBlackout(bool),
    StreamProofBlur(bool),
    StreamProofAuto(bool),
}

/// My account's and the Discord page's buttons.
#[derive(Clone, Debug)]
pub enum AccountEvent {
    Reconnect,
    CustomStatus,
    SignOut,
    Unlink,
    Unblock(String),
    MoreBlocked,
    Open(&'static str),
}

/// Game Activity's draft: the executable and name being written, the game
/// being edited (by its place), and whether the last save was refused.
#[derive(Default)]
pub struct GameDraft {
    pub executable: String,
    pub name: String,
    pub editing: Option<usize>,
    pub invalid: bool,
}

#[derive(Clone, Debug)]
pub enum GameEvent {
    Show(bool),
    Executable(String),
    Name(String),
    Edit(usize),
    Remove(usize),
    Save,
    Cancel,
}

fn pref(pref: Pref) -> Message {
    Message::Settings(Event::Pref(pref))
}

/// The minutes alone in a call Voice offers to leave after; 0 never.
pub(super) const LEAVE_ALONE: [u16; 5] = [0, 1, 5, 10, 30];

impl Settings {
    pub(in crate::settings) fn pref(&mut self, pref: Pref, cx: &mut Cx<'_>) {
        let prefs = &mut cx.layout.prefs;
        match pref {
            Pref::TwelveHour(on) => {
                prefs.twelve_hour_clock = on;
                prefs.apply_clock();
                cx.keep("twelve_hour_clock", on);
                cx.request(Request::Changed(Shown::Clock));
            }
            Pref::Seconds(on) => {
                prefs.clock_seconds = on;
                cx.keep("clock_seconds", on);
                cx.request(Request::Changed(Shown::Clock));
            }
            Pref::DateFormat(index) => {
                prefs.date_format = Some(index as i32);
                prefs.apply_clock();
                cx.keep("date_format", index);
                cx.request(Request::Changed(Shown::Clock));
            }
            Pref::TextSize(index) => {
                prefs.text_size = Some(index as i32);
                cx.keep("text_size", index);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::Animate(index) => {
                let animate = ANIMATES[index.min(2)];
                prefs.animate = animate;
                cx.keep("animate", animate);
            }
            Pref::Spellcheck(on) => {
                prefs.spellcheck = Some(on);
                cx.keep("spellcheck", on);
                cx.request(Request::Spelling);
            }
            Pref::SpellcheckLanguage(language, on) => {
                let mut chosen = crate::spelling::languages(prefs);
                chosen.retain(|each| *each != language);
                if on {
                    chosen.push(language);
                }
                let tags = crate::spelling::tags(&chosen);
                prefs.spellcheck_languages = Some(tags.clone());
                cx.keep("spellcheck_languages", tags);
                cx.request(Request::Spelling);
            }
            Pref::LinkPreviews(on) => {
                prefs.link_previews = Some(on);
                cx.keep("link_previews", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::Compact(on) => {
                prefs.compact = on;
                cx.keep("compact", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::Reactions(on) => {
                prefs.reactions = Some(on);
                cx.keep("reactions", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::Spoilers(index) => {
                let spoilers = index.min(2) as u8;
                prefs.spoilers = spoilers;
                cx.keep("spoilers", spoilers);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::OfficialStyle(index) => {
                let style = index.min(3) as u8;
                prefs.official_style = style;
                cx.keep("official_style", style);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::CollapseLong(on) => {
                cx.layout.collapse_long = on;
                cx.keep("collapse_long", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::BoostGems(on) => {
                prefs.boost_gems = Some(on);
                cx.keep("boost_gems", on);
                cx.request(Request::Changed(Shown::Roster));
            }
            Pref::ShareTyping(on) => {
                prefs.share_typing = Some(on);
                cx.client.share_typing = on;
                cx.keep("share_typing", on);
            }
            Pref::ReplyPing(on) => {
                prefs.reply_ping = Some(on);
                cx.keep("reply_ping", on);
                cx.dispatch(Action::ReplyPing(on));
            }
            Pref::ReactionNotifications(kind) => {
                cx.dispatch(Action::ReactionNotifications(kind));
            }
            Pref::StripTracking(on) => {
                prefs.strip_tracking = Some(on);
                cx.keep("strip_tracking", on);
                cx.dispatch(Action::StripTracking(on));
            }
            Pref::Notifications(on) => {
                prefs.notifications = Some(on);
                cx.keep("notifications", on);
            }
            Pref::FriendGames(on) => {
                prefs.friend_games = on;
                cx.keep("friend_games", on);
            }
            Pref::NewServers(chosen) => {
                prefs.new_servers = chosen;
                backcord_core::extras::set_new_server_settings(chosen);
                cx.keep("new_servers", chosen);
            }
            Pref::InAppNotifications(on) => {
                prefs.in_app_notifications = Some(on);
                cx.keep("in_app_notifications", on);
            }
            Pref::UnreadBadge(on) => {
                prefs.unread_badge = Some(on);
                cx.keep("unread_badge", on);
            }
            Pref::TaskbarFlashing(on) => {
                prefs.taskbar_flashing = Some(on);
                cx.keep("taskbar_flashing", on);
            }
            Pref::FocusMode(on) => {
                prefs.focus_mode = on;
                cx.keep("focus_mode", on);
            }
            Pref::GameMode(on) => {
                prefs.game_mode = Some(on);
                cx.keep("game_mode", on);
            }
            Pref::DiscordPages(on) => {
                prefs.discord_pages = Some(on);
                cx.keep("discord_pages", on);
                backcord_core::discord::allow_discord_pages(on);
            }
            Pref::LeaveAlone(index) => {
                let minutes = LEAVE_ALONE.get(index).copied().unwrap_or(0);
                prefs.leave_alone_after = minutes;
                cx.keep("leave_alone_after", minutes);
            }
            Pref::DisableAllSounds(on) => {
                crate::call::disable_all_sounds(cx.client.root(), prefs, on);
            }
            Pref::SoundPreset(index) => {
                let voice = &mut cx.layout.voice;
                voice.sound_preset = index
                    .checked_sub(1)
                    .filter(|&preset| preset < voice.sound_presets.len());
                cx.keep("sound_preset", cx.layout.voice.sound_preset);
                try_sound(cx, Sound::Join);
            }
            Pref::NewPreset => {
                new_preset(cx);
            }
            Pref::DeletePreset => {
                let voice = &mut cx.layout.voice;
                if let Some(index) = voice.sound_preset.take()
                    && index < voice.sound_presets.len()
                {
                    voice.sound_presets.remove(index);
                }
                keep_presets(cx);
            }
            Pref::PresetName(name) => {
                let voice = &mut cx.layout.voice;
                if let Some(preset) = voice
                    .sound_preset
                    .and_then(|index| voice.sound_presets.get_mut(index))
                {
                    preset.name = name.chars().take(PRESET_NAME).collect();
                    cx.keep("sound_presets", &cx.layout.voice.sound_presets);
                }
            }
            Pref::ClearSound(index) => {
                let voice = &mut cx.layout.voice;
                if let Some(&sound) = Sound::ALL.get(index)
                    && let Some(preset) = voice
                        .sound_preset
                        .and_then(|index| voice.sound_presets.get_mut(index))
                {
                    preset.files.remove(&sound);
                    keep_presets(cx);
                    try_sound(cx, sound);
                }
            }
            Pref::SoundVolume(value, done) => {
                cx.layout.voice.sound_volume = Some(value.min(200) as u8);
                if done {
                    cx.keep("sound_volume", value.min(200));
                    try_sound(cx, Sound::Message);
                }
            }
            Pref::EachSound(index, value, done) => {
                let Some(&sound) = Sound::ALL.get(index) else {
                    return;
                };
                let each = &mut cx.layout.voice.each_sound;
                if value >= 100 {
                    each.remove(&sound);
                } else {
                    each.insert(sound, value as u8);
                }
                if done {
                    cx.keep("each_sound", &cx.layout.voice.each_sound);
                    try_sound(cx, sound);
                }
            }
            Pref::PlaySound(index) => {
                if let Some(&sound) = Sound::ALL.get(index) {
                    try_sound(cx, sound);
                }
            }
            Pref::GpuRendering(on) => {
                prefs.gpu_rendering = Some(on);
                cx.keep("gpu_rendering", on);
            }
            Pref::GpuEncoding(on) => {
                cx.layout.voice.gpu_encoding = Some(on);
                backcord_core::stream_worker::set_hardware_encoding(on);
                cx.keep("gpu_encoding", on);
            }
            Pref::CloseToTray(on) => {
                prefs.close_to_tray = Some(on);
                cx.keep("close_to_tray", on);
            }
            Pref::MultipleWindows(on) => {
                prefs.multiple_windows = on;
                cx.keep("multiple_windows", on);
            }
            Pref::DeveloperMode(on) => {
                cx.layout.developer_mode = on;
                cx.keep("developer_mode", on);
            }
            // The cache keeps its size beside its files, which it reads as
            // it opens, before the window's settings.
            Pref::MediaBudget(bytes) => backcord_core::media_cache::set_budget(bytes),
            Pref::ClearMedia => backcord_core::media_cache::clear(),
            Pref::ShowHiddenChannels(on) => {
                prefs.show_hidden_channels = on;
                cx.keep("show_hidden_channels", on);
                cx.dispatch(Action::ShowHiddenChannels(on));
            }
            Pref::SyncReads(on) => {
                prefs.sync_discord_reads = Some(on);
                cx.keep("sync_discord_reads", on);
                cx.dispatch(Action::SyncDiscordReads(on));
            }
            Pref::HideBlocked(on) => {
                cx.layout.hide_blocked = on;
                cx.keep("hide_blocked", on);
                cx.dispatch(Action::HideBlocked(on));
            }
            Pref::CheckUpdates(on) => {
                prefs.check_for_updates = Some(on);
                cx.keep("check_for_updates", on);
                if on {
                    cx.request(Request::LookForUpdates(true));
                }
            }
            Pref::Nightlies(on) => {
                prefs.update_nightlies = on;
                cx.keep("update_nightlies", on);
            }
            Pref::StartOnSignIn(on) => {
                match crate::desktop::desktop().set_autostart(on) {
                    Ok(()) => tracing::info!(start = on, "starting at sign-in changed"),
                    Err(error) => tracing::warn!(%error, "could not change starting at sign-in"),
                }
                self.read_platform_choices();
            }
            Pref::SystemTitleBar(on) => {
                cx.layout.system_title_bar = Some(on);
                cx.keep("system_title_bar", on);
                cx.request(Request::TitleBar(on));
            }
            Pref::Language(index) => language::choose(index, cx),
            Pref::Translation(change) => {
                self.open = None;
                language::translation(change, cx);
            }
            Pref::PhoenixAnimations(on) => {
                prefs.phoenix_animations = Some(on);
                backcord_iced_kit::widgets::motion::set_phoenix(on);
                cx.keep("phoenix_animations", on);
            }
            Pref::FlamingButtons(on) => {
                prefs.flaming_buttons = Some(on);
                cx.keep("flaming_buttons", on);
            }
            Pref::NeonIcons(on) => {
                prefs.neon_icons = Some(on);
                cx.keep("neon_icons", on);
            }
            Pref::AvatarNeon(on) => {
                prefs.avatar_neon = Some(on);
                cx.keep("avatar_neon", on);
            }
            Pref::AvatarNeonMono(mono) => {
                prefs.avatar_neon_mono = Some(mono);
                cx.keep("avatar_neon_mono", mono);
            }
            Pref::AvatarNeonColour(colour) => {
                prefs.avatar_neon_colour = colour;
                self.neon_hex = None;
                cx.keep("avatar_neon_colour", colour);
            }
            Pref::NeonIconsMono(mono) => {
                prefs.neon_icons_mono = Some(mono);
                cx.keep("neon_icons_mono", mono);
            }
            Pref::NeonIconsColour(colour) => {
                prefs.neon_icons_colour = colour;
                self.neon_hex = None;
                cx.keep("neon_icons_colour", colour);
            }
            Pref::NeonHex(avatar, typed) => {
                if let Some(colour) = super::appearance::hex_colour(&typed) {
                    if avatar {
                        prefs.avatar_neon_colour = Some(colour);
                        cx.keep("avatar_neon_colour", colour);
                    } else {
                        prefs.neon_icons_colour = Some(colour);
                        cx.keep("neon_icons_colour", colour);
                    }
                }
                self.neon_hex = Some((avatar, typed));
            }
            Pref::AvatarNeonGlow(value, done) => {
                let percent = value.clamp(1, 100) as u8;
                prefs.avatar_neon_glow = Some(percent);
                if done {
                    cx.keep("avatar_neon_glow", percent);
                }
            }
            Pref::NeonIconsGlow(value, done) => {
                let percent = value.clamp(1, 100) as u8;
                prefs.neon_icons_glow = Some(percent);
                if done {
                    cx.keep("neon_icons_glow", percent);
                }
            }
            Pref::AvatarGlow(on) => {
                prefs.avatar_glow = Some(on);
                cx.keep("avatar_glow", on);
            }
            Pref::NeonGlow(value, done) => {
                let percent = value.min(100) as u8;
                prefs.neon_glow = Some(percent);
                backcord_iced_kit::style::set_glow(percent);
                if done {
                    cx.keep("neon_glow", percent);
                }
            }
            Pref::Corners(value, done) => {
                let percent = value.min(200) as u8;
                prefs.corners = Some(percent);
                backcord_iced_kit::renderer::set_corners(u32::from(percent));
                if done {
                    cx.keep("corners", percent);
                }
            }
            Pref::Round(value, done) => {
                let percent = value.min(100) as u8;
                prefs.round = Some(percent);
                backcord_iced_kit::renderer::set_rounds(u32::from(percent));
                if done {
                    cx.keep("round", percent);
                }
            }
            Pref::WindowCorners(value, done) => {
                let corners = crate::window_bar::window_corners(value);
                // Windows takes it at once; told again only as it changes.
                let changed = prefs.window_corners != Some(corners);
                prefs.window_corners = Some(corners);
                if done {
                    cx.keep("window_corners", corners);
                }
                if changed {
                    cx.request(Request::WindowCorners);
                }
            }
            Pref::Island(on) => {
                prefs.island = Some(on);
                cx.keep("island", on);
            }
            Pref::IslandStyle(style) => {
                let style = style.min(1) as u8;
                prefs.island_style = Some(style);
                cx.keep("island_style", style);
            }
            Pref::IslandOpacity(value, done) => {
                let value = value.min(100) as u8;
                prefs.island_opacity = Some(value);
                if done {
                    cx.keep("island_opacity", value);
                }
            }
            Pref::IslandGlow(value, done) => {
                let value = value.min(100) as u8;
                prefs.island_glow = Some(value);
                if done {
                    cx.keep("island_glow", value);
                }
            }
            Pref::IslandSpeed(value, done) => {
                let value = value.min(100) as u8;
                prefs.island_speed = Some(value);
                if done {
                    cx.keep("island_speed", value);
                }
            }
            Pref::IslandRadius(value, done) => {
                let value = value.min(22) as u8;
                prefs.island_radius = Some(value);
                if done {
                    cx.keep("island_radius", value);
                }
            }
            Pref::IslandBorder(value, done) => {
                let value = value.min(4) as u8;
                prefs.island_border = Some(value);
                if done {
                    cx.keep("island_border", value);
                }
            }
            Pref::IslandColor(colour) => {
                prefs.island_color = colour;
                cx.keep("island_color", colour);
            }
            Pref::IslandInk(colour) => {
                prefs.island_ink = colour;
                cx.keep("island_ink", colour);
            }
            Pref::HideOthersTyping(on) => {
                prefs.hide_others_typing = Some(on);
                cx.keep("hide_others_typing", on);
            }
            Pref::StreamProof(on) => {
                prefs.stream_proof = Some(on);
                cx.keep("stream_proof", on);
                cx.request(Request::StreamProof);
            }
            Pref::StreamProofLocation(index) => {
                prefs.stream_proof_location = Some(index);
                cx.keep("stream_proof_location", index);
            }
            Pref::StreamProofBlackout(on) => {
                prefs.stream_proof_blackout = Some(on);
                cx.keep("stream_proof_blackout", on);
                cx.request(Request::StreamProof);
            }
            Pref::StreamProofBlur(on) => {
                prefs.stream_proof_blur = Some(on);
                cx.keep("stream_proof_blur", on);
                cx.request(Request::StreamProof);
            }
            Pref::StreamProofAuto(on) => {
                prefs.stream_proof_auto = Some(on);
                cx.keep("stream_proof_auto", on);
            }
            Pref::ViewIcons(on) => {
                prefs.view_icons = Some(on);
                cx.keep("view_icons", on);
            }
            Pref::IconFormat(index) => {
                prefs.icon_format = Some(index);
                cx.keep("icon_format", index);
            }
            Pref::IconSize(index) => {
                prefs.icon_size = Some(index);
                cx.keep("icon_size", index);
            }
            Pref::ClickableRoles(on) => {
                prefs.clickable_roles = Some(on);
                cx.keep("clickable_roles", on);
            }
            Pref::PermissionsViewer(on) => {
                prefs.permissions_viewer = Some(on);
                cx.keep("permissions_viewer", on);
            }
            Pref::SplitLongMessages(on) => {
                prefs.split_long_messages = Some(on);
                backcord_core::extras::set_split_long(on);
                cx.keep("split_long_messages", on);
            }
            Pref::MessageLogger(on) => {
                prefs.message_logger = Some(on);
                backcord_core::extras::set_message_logger(on);
                cx.keep("message_logger", on);
            }
            Pref::MessageLoggerOwn(on) => {
                prefs.message_logger_own = Some(on);
                backcord_core::extras::set_log_own(on);
                cx.keep("message_logger_own", on);
            }
            Pref::MessageLog(setting) => crate::message_log::set(setting, cx),
            Pref::PlatformIndicators(on) => {
                prefs.platform_indicators = Some(on);
                cx.keep("platform_indicators", on);
            }
            Pref::EmulatedPlatform(index) => {
                prefs.emulated_platform = Some(index);
                crate::settings::emulate_platform(prefs);
                cx.keep("emulated_platform", index);
            }
            Pref::EmulationDepth(index) => {
                prefs.emulation_depth = Some(index);
                crate::settings::emulate_platform(prefs);
                cx.keep("emulation_depth", index);
            }
            Pref::AntiDisconnect(on) => {
                prefs.anti_disconnect = Some(on);
                cx.dispatch(backcord_core::application::Action::AntiDisconnect(on));
                cx.keep("anti_disconnect", on);
            }
            Pref::RejoinVoice(on) => {
                prefs.rejoin_voice = Some(on);
                cx.keep("rejoin_voice", on);
            }
            Pref::AutoUnmute(on) => {
                prefs.auto_unmute = Some(on);
                cx.dispatch(backcord_core::application::Action::AutoUnmute(on));
                cx.keep("auto_unmute", on);
            }
            Pref::KeepNickname(on) => {
                prefs.keep_nickname = Some(on);
                backcord_core::extras::set_keep_nickname(on);
                cx.keep("keep_nickname", on);
            }
            Pref::RoomMode(on) => {
                prefs.room_mode = Some(on);
                backcord_core::room::set_on(on);
                cx.keep("room_mode", on);
            }
            Pref::AntiGroupCall(on) => {
                prefs.anti_group_call = Some(on);
                cx.dispatch(backcord_core::application::Action::AntiGroupCall(on));
                cx.keep("anti_group_call", on);
            }
            Pref::AutoDelete(on) => {
                prefs.auto_delete = Some(on);
                crate::settings::auto_delete(prefs);
                cx.keep("auto_delete", on);
            }
            Pref::AutoDeleteAfter(index) => {
                prefs.auto_delete_after = Some(index);
                crate::settings::auto_delete(prefs);
                cx.keep("auto_delete_after", index);
            }
            Pref::AutoBump(on) => {
                prefs.auto_bump = Some(on);
                crate::settings::auto_bump(prefs);
                cx.keep("auto_bump", on);
            }
            Pref::AutoBumpChannel(text) => {
                prefs.auto_bump_channel = Some(text.clone());
                crate::settings::auto_bump(prefs);
                cx.keep("auto_bump_channel", text);
            }
            Pref::AutoVoiceStatus(on) => {
                prefs.auto_voice_status = Some(on);
                let wanted = crate::settings::auto_voice_status(prefs);
                cx.dispatch(backcord_core::application::Action::AutoVoiceStatus(wanted));
                cx.keep("auto_voice_status", on);
            }
            Pref::CustomActivity(on) => {
                prefs.custom_activity = Some(on);
                crate::settings::custom_activity(prefs);
                cx.keep("custom_activity", on);
            }
            Pref::CustomActivityText(field, text) => {
                let data = prefs
                    .custom_activity_data
                    .get_or_insert_with(Default::default);
                extras::write_activity(data, field, text);
                crate::settings::custom_activity(prefs);
                let kept = prefs.custom_activity_data.clone();
                cx.keep("custom_activity_data", kept);
            }
            Pref::CustomActivityKind(kind) => {
                prefs
                    .custom_activity_data
                    .get_or_insert_with(Default::default)
                    .kind = kind;
                crate::settings::custom_activity(prefs);
                let kept = prefs.custom_activity_data.clone();
                cx.keep("custom_activity_data", kept);
            }
            Pref::CustomActivityTimes(times) => {
                prefs
                    .custom_activity_data
                    .get_or_insert_with(Default::default)
                    .times = times;
                crate::settings::custom_activity(prefs);
                let kept = prefs.custom_activity_data.clone();
                cx.keep("custom_activity_data", kept);
            }
            Pref::AutoVoiceStatusText(text) => {
                prefs.auto_voice_status_text = Some(text.clone());
                let wanted = crate::settings::auto_voice_status(prefs);
                cx.dispatch(backcord_core::application::Action::AutoVoiceStatus(wanted));
                cx.keep("auto_voice_status_text", text);
            }
            Pref::AutoVoiceStatusPlain(text) => {
                prefs.auto_voice_status_plain = Some(text.clone());
                let wanted = crate::settings::auto_voice_status(prefs);
                cx.dispatch(backcord_core::application::Action::AutoVoiceStatus(wanted));
                cx.keep("auto_voice_status_plain", text);
            }
            Pref::AutoVoiceStatusLearn(on) => {
                prefs.auto_voice_status_learn = Some(on);
                let wanted = crate::settings::auto_voice_status(prefs);
                cx.dispatch(backcord_core::application::Action::AutoVoiceStatus(wanted));
                cx.keep("auto_voice_status_learn", on);
            }
            Pref::AutoVoiceStatusExcluded(text) => {
                prefs.auto_voice_status_excluded = Some(text.clone());
                let wanted = crate::settings::auto_voice_status(prefs);
                cx.dispatch(backcord_core::application::Action::AutoVoiceStatus(wanted));
                cx.keep("auto_voice_status_excluded", text);
            }
            Pref::MessageLinkPreviews(on) => {
                prefs.message_link_previews = Some(on);
                cx.dispatch(backcord_core::application::Action::HideMessageLinks(!on));
                cx.keep("message_link_previews", on);
            }
            Pref::WebVideos(on) => {
                prefs.web_videos = Some(on);
                cx.keep("web_videos", on);
            }
            Pref::RelationshipNotifier(on) => {
                prefs.relationship_notifier = Some(on);
                crate::settings::relationship_notifier(prefs);
                cx.keep("relationship_notifier", on);
            }
            Pref::RelationshipKind(index, on) => {
                let (switch, key) = match index {
                    0 => (&mut prefs.relationship_friends, "relationship_friends"),
                    1 => (&mut prefs.relationship_requests, "relationship_requests"),
                    2 => (&mut prefs.relationship_groups, "relationship_groups"),
                    3 => (&mut prefs.relationship_servers, "relationship_servers"),
                    _ => (&mut prefs.relationship_offline, "relationship_offline"),
                };
                *switch = Some(on);
                crate::settings::relationship_notifier(prefs);
                cx.keep(key, on);
            }
            Pref::FakeNitro(on) => {
                prefs.fake_nitro = Some(on);
                crate::settings::fake_nitro(prefs);
                cx.keep("fake_nitro", on);
            }
            Pref::FakeNitroSize(index) => {
                prefs.fake_nitro_size = Some(index);
                crate::settings::fake_nitro(prefs);
                cx.keep("fake_nitro_size", index);
            }
            Pref::FakeNitroMasked(on) => {
                prefs.fake_nitro_masked = Some(on);
                crate::settings::fake_nitro(prefs);
                cx.keep("fake_nitro_masked", on);
            }
            Pref::FakeNitroReceived(on) => {
                prefs.fake_nitro_received = Some(on);
                crate::settings::fake_nitro(prefs);
                cx.keep("fake_nitro_received", on);
            }
            Pref::BadgeSpoofer(on) => {
                prefs.badge_spoofer = Some(on);
                let settings = prefs.badge_spoofer();
                cx.dispatch(Action::SpoofBadges(settings));
                cx.keep("badge_spoofer", on);
            }
            Pref::SpoofedBadge(index, on) => {
                let badges = prefs.badge_spoofer().with(index, on).badges;
                prefs.badge_spoofer_badges = Some(badges);
                let settings = prefs.badge_spoofer();
                cx.dispatch(Action::SpoofBadges(settings));
                cx.keep("badge_spoofer_badges", badges);
            }
            Pref::SpoofedHouse(index) | Pref::SpoofedNitro(index) | Pref::SpoofedBoost(index) => {
                let (chosen, key) = match pref {
                    Pref::SpoofedHouse(_) => {
                        (&mut prefs.badge_spoofer_house, "badge_spoofer_house")
                    }
                    Pref::SpoofedNitro(_) => {
                        (&mut prefs.badge_spoofer_nitro, "badge_spoofer_nitro")
                    }
                    _ => (&mut prefs.badge_spoofer_boost, "badge_spoofer_boost"),
                };
                *chosen = Some(index);
                let settings = prefs.badge_spoofer();
                cx.dispatch(Action::SpoofBadges(settings));
                cx.keep(key, index);
            }
            Pref::SpoofRealBadges(on) => {
                prefs.badge_spoofer_real = Some(on);
                let settings = prefs.badge_spoofer();
                cx.dispatch(Action::SpoofBadges(settings));
                cx.keep("badge_spoofer_real", on);
            }
            Pref::FollowVoice(on) => {
                prefs.follow_voice = Some(on);
                if !on {
                    cx.dispatch(backcord_core::application::Action::FollowVoice(None));
                }
                cx.keep("follow_voice", on);
            }
            Pref::ProxyOn(on) => {
                prefs.proxy_on = Some(on);
                cx.keep("proxy_on", on);
            }
            Pref::Proxy(address) => {
                prefs.proxy = Some(address.clone());
                cx.keep("proxy", address);
            }
            Pref::Dns(index) => {
                prefs.dns = Some(index);
                cx.keep("dns", index);
            }
            Pref::DnsCustom(server) => {
                prefs.dns_custom = Some(server.clone());
                cx.keep("dns_custom", server);
            }
            Pref::NoPushToTalk(on) => {
                prefs.no_push_to_talk = Some(on);
                backcord_core::push_to_talk::set_ignore_required(on);
                cx.keep("no_push_to_talk", on);
            }
        }
        cx.touch();
    }
}

/// A preset's name, at its longest.
pub(super) const PRESET_NAME: usize = 40;

/// A new preset, a copy of the one playing (empty for Discord's), named
/// after its place, which then plays. Its place.
fn new_preset(cx: &mut Cx<'_>) -> usize {
    let voice = &mut cx.layout.voice;
    let files = voice
        .preset()
        .map(|preset| preset.files.clone())
        .unwrap_or_default();
    let name = (voice.sound_presets.len() + 1..)
        .map(|number| format!("Preset {number}"))
        .find(|name| {
            voice
                .sound_presets
                .iter()
                .all(|preset| &preset.name != name)
        })
        .unwrap_or_default();
    voice
        .sound_presets
        .push(crate::layout::SoundPreset { name, files });
    let index = voice.sound_presets.len() - 1;
    voice.sound_preset = Some(index);
    keep_presets(cx);
    index
}

/// Keeps the presets and the one playing, and lets go of the files no
/// preset chooses any more.
fn keep_presets(cx: &Cx<'_>) {
    let voice = &cx.layout.voice;
    cx.keep("sound_presets", &voice.sound_presets);
    cx.keep("sound_preset", voice.sound_preset);
    let folder = cx.client.root().join(backcord_core::sounds::FOLDER);
    let Ok(files) = std::fs::read_dir(&folder) else {
        return;
    };
    for file in files.flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        let chosen = voice
            .sound_presets
            .iter()
            .any(|preset| preset.files.values().any(|kept| kept.file == name));
        if name.starts_with(CHOSEN)
            && !chosen
            && let Err(error) = std::fs::remove_file(file.path())
        {
            tracing::warn!(%error, "could not delete a sound no preset chooses");
        }
    }
}

/// How the copies of chosen files start their names in the sounds' folder.
const CHOSEN: &str = "chosen-";

/// Copies the file at `path` into the data folder `root`'s sounds, once
/// it's a sound BACKCORD can play of at most [`LARGEST_FILE`]. Off the
/// window's thread: it reads and decodes the file.
///
/// [`LARGEST_FILE`]: backcord_core::sounds::LARGEST_FILE
pub fn copy_sound(
    root: &std::path::Path,
    path: &std::path::Path,
) -> Result<crate::layout::ChosenSound, String> {
    use backcord_iced_kit::i18n::tr;
    let large = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    if large > backcord_core::sounds::LARGEST_FILE as u64 {
        return Err(tr("That file is over 4 MB.").to_owned());
    }
    let data = std::fs::read(path).map_err(|error| error.to_string())?;
    backcord_core::sounds::check(&data)
        .map_err(|_| tr("That file isn't a sound BACKCORD can play.").to_owned())?;
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| extension.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("mp3")
        .to_ascii_lowercase();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let file = format!("{CHOSEN}{stamp}.{extension}");
    let folder = root.join(backcord_core::sounds::FOLDER);
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(folder.join(&file), &data))
        .map_err(|error| error.to_string())?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.clone());
    Ok(crate::layout::ChosenSound { file, name })
}

impl Settings {
    /// A file chosen for the sound at `index` in `Sound::ALL`, copied in:
    /// it goes in the preset playing, or in a new one in place of
    /// Discord's.
    pub(in crate::settings) fn sound_picked(
        &mut self,
        index: usize,
        picked: Result<crate::layout::ChosenSound, String>,
        cx: &mut Cx<'_>,
    ) {
        let Some(&sound) = Sound::ALL.get(index) else {
            return;
        };
        match picked {
            Err(why) => self.sound_note = Some(why),
            Ok(chosen) => {
                self.sound_note = None;
                let preset = match cx.layout.voice.sound_preset {
                    Some(preset) if preset < cx.layout.voice.sound_presets.len() => preset,
                    _ => new_preset(cx),
                };
                cx.layout.voice.sound_presets[preset]
                    .files
                    .insert(sound, chosen);
                keep_presets(cx);
                try_sound(cx, sound);
            }
        }
        cx.touch();
    }
}

/// One of BACKCORD's sounds, to try a setting, on the call's speakers.
fn try_sound(cx: &Cx<'_>, sound: Sound) {
    let voice = &cx.state().voice;
    let root = cx.client.root();
    backcord_core::sounds::play(
        root,
        cx.layout.voice.sound_file(root, sound),
        sound,
        cx.layout.voice.sound_gain(sound),
        voice.speaker.as_deref(),
    );
}

impl<'a> Page<'a> {
    /// A switch that flips a preference.
    fn flip(
        self,
        label: &'a str,
        description: &'a str,
        on: bool,
        make: fn(bool) -> Pref,
    ) -> Element<'a, Message> {
        switch(label, on, Some(pref(make(!on))))
            .description(description)
            .view(self.cx.look)
    }
}

fn account_message(event: AccountEvent) -> Message {
    Message::Settings(Event::Account(event))
}

/// Messages' text at a size: 14 px small, 15 default, 18 large.
pub fn message_size(text_size: Option<i32>) -> f32 {
    match text_size {
        Some(0) => 14.0,
        Some(2) => 18.0,
        _ => 15.0,
    }
}
