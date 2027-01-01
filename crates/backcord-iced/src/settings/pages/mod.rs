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
pub mod accessibility;
mod account;
pub mod alert_extras_page;
pub mod batches;
pub mod plugin_homes;
pub(super) use account::BLOCKED_STEP;
pub mod account_security;
pub use account_security::SecurityEvent;
mod account_status;
mod advanced;
mod billing;
mod devices;
mod discord;
pub mod discord_changes;
#[cfg(test)]
pub use discord::blocked_matching;
pub use discord::blocked_pictures;
mod extras;
#[cfg(test)]
pub use extras::PluginGroup;
pub use extras::music_presence;
pub use extras::{
    AUTO_STATUS_FIELD, Extra, PluginSwitch, apply_av, apply_local_decoration, auto_bump,
    auto_delete, auto_voice_status, custom_activity, emulate_platform, fake_nitro,
    relationship_notifier, timed_messages,
};
pub(super) use extras::{apply_virtual_camera, list_plugins};
mod chatwin_page;
mod compose_plus;
mod composing;
mod connection;
mod local_access;
pub use compose_plus::apply as apply_compose_plus;
mod saved_replies_page;
pub use saved_replies_page::Editor as SavedReplies;
pub mod chat_extras_page;
pub mod sendguard_settings;
#[cfg(test)]
pub use composing::Setting as ComposingSetting;
pub use composing::{Drafts as ComposingDrafts, apply as apply_composing, scheduled_list};
mod quick_tools;
#[cfg(test)]
pub use quick_tools::Setting as QuickSetting;
pub use quick_tools::apply as apply_quick_tools;
pub mod profile_plugins;
pub use profile_plugins::apply as apply_profile_plugins;
pub mod server_plugins;
pub use server_plugins::apply as apply_server_plugins;
mod clip_editor;
mod wipe_dms;
pub use wipe_dms::confirmed as wipe_confirmed;
pub mod call_rules_page;
pub mod localedit;
pub mod people_plus;
mod wipe_servers;
pub use clip_editor::{ClipEditor, EditorEvent};
mod clips;
mod data_privacy;
pub use clips::ClipsEvent;
pub use data_privacy::DataEvent;
mod games;
pub use games::ignored_activities;
mod help;
pub(super) use help::Help;
#[cfg(test)]
pub use help::places as help_places;
mod inventory;
pub(super) use inventory::{BOOST_SEARCH, gift_link, typed_code};
mod language;
pub use language::{Translation, language, show_language};
mod overlay;
pub use overlay::OverlayEvent;
mod linked;
pub use linked::app_pictures;
pub mod automation_extras_page;
pub mod call_extras_page;
pub mod call_tools_page;
pub mod channel_extras_page;
pub mod compose_extras_page;
pub mod developer_tools_page;
pub(super) mod family_center;
pub mod fun_extras_page;
pub mod image_extras_page;
pub mod inbox_to_do_page;
pub mod inspect_tools_page;
pub mod look_extras_page;
pub mod look_plugins;
mod messages;
pub mod mute_topics_page;
pub(super) mod notifications;
mod notify_plugins;
pub mod outside_services_page;
pub mod outside_window_page;
pub(super) mod page_reset;
pub mod picture_place;
pub mod place_tools_page;
pub mod reply_extras_page;
mod slow_frames_page;
pub mod small_tools_page;
pub mod sound_extras_page;
pub mod sound_maker;
pub mod sound_pack;
pub mod storage;
pub mod system_tools_page;
pub mod text_extras_page;
pub mod usage;
pub mod view_extras_page;
pub mod ways_around_page;
pub mod web_extras_page;
pub use family_center::{FamilyEvent, FamilyView};
pub mod presence_plugins;
pub mod purge_plugins;
mod risky_mass;
pub mod risky_plugins;
mod streamer;
pub mod tool_plugins;
pub mod trust;
pub(crate) mod ui_tweaks;
#[cfg(test)]
pub use notify_plugins::Setting as NotifySetting;
pub use notify_plugins::{
    People, listed_person, mark_person, notify_rules, offered as notify_menus, quiet_now,
    within as within_minutes,
};
mod privacy;
pub use privacy::PrivacyEvent;
mod badge_farm;
mod questify;
#[cfg(test)]
pub use questify::QuestifyChange;
mod security;
pub use security::network;
pub mod guard_extras_page;
mod sysplus_system;
mod tweaks;
pub use tweaks::{Tweak, auto_theme, auto_theme_due, clean_name};

/// The choices of Messages' animations, of the date's order, of the sound
/// set and of the text's size, in the order they show.
const ANIMATES: [Animate; 4] = [
    Animate::Focused,
    Animate::Always,
    Animate::Never,
    Animate::Pointed,
];

// With a variant for each batch of plug-ins, which holds a change to its
// settings (`plugin_batches.rs`).
plugin_batches! { with_batches settings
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
    FoldBlocks(bool),
    BoostGems(bool),
    ShareTyping(bool),
    ReplyPing(bool),
    StripTracking(bool),
    /// Chat's Search on This PC, Search Inside Files, Pin for Me and
    /// Bookmark Folders.
    SearchHere(bool),
    SearchFilesHere(bool),
    PinForMe(bool),
    BookmarkFolders(bool),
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
    /// One of the notification plug-ins' settings.
    NotifyPlugin(notify_plugins::Setting),
    /// One of the tweaks' settings (`tweaks.rs`).
    Tweak(tweaks::Setting),
    /// A risky plug-in's switch or setting (`risky_plugins.rs`).
    Risky(risky_plugins::Setting),
    /// The look plug-ins (`look_plugins.rs`).
    Look(look_plugins::Setting),
    /// A tool's switch or setting (`tool_plugins.rs`).
    Tools(tool_plugins::Setting),
    /// Solo media's or Solo testo's switch or setting (`purge_plugins.rs`).
    AutoPurge(purge_plugins::Setting),
    /// A status or rich presence plug-in's switch or setting
    /// (`presence_plugins.rs`).
    Presence(presence_plugins::Setting),
    /// One of Accessibility's settings (`accessibility.rs`).
    Access(accessibility::Setting),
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
    GpuLowPower(bool),
    TrimMemory(bool),
    DataSaver(bool),
    BatteryMode(bool),
    SlowFrames(bool),
    /// Settings Backup's daily copy.
    SettingsCopies(bool),
    CustomIcon(Option<String>),
    GpuEncoding(bool),
    GpuDecoding(bool),
    CloseToTray(bool),
    MultipleWindows(bool),
    /// Allow discord.com to open links in BACKCORD.
    DiscordPages(bool),
    /// Local access: cut off a program connected to the local RPC server,
    /// or no longer let an application, by its id, send game invites.
    DisconnectProgram(u64),
    ForgetInviter(String),
    /// An Activity's sign-ins ask again, by its key in `activity_grants`.
    ForgetActivity(String),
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
    UpdateGoesBack(bool),
    StartOnSignIn(bool),
    SystemTitleBar(bool),
    PhoenixAnimations(bool),
    MenuMotion(bool),
    /// Animation speed, by its place in `motion::Speed::ALL`.
    MotionSpeed(u8),
    ReduceMotion(bool),
    DetailedLogs(bool),
    SmallerPreviews(bool),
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
    /// Black Glass's glass opacity, 5 to 95 %, and whether let go of.
    GlassOpacity(u32, bool),
    /// Black Glass's blur, 0 to 100, and whether let go of.
    GlassBlur(u32, bool),
    /// The corners' roundness slider, 0 to 200, and whether let go of.
    Corners(u32, bool),
    /// Circles' and pills' roundness, 0 to 100, and whether let go of.
    Round(u32, bool),
    /// The window's corners in pixels, 0 to 8, and whether let go of.
    WindowCorners(u32, bool),
    /// The Dynamic Island: on, its style (0 glass, 1 OLED), its sliders
    /// (and whether let go of), its glow's and text's colours.
    Island(bool),
    PerfBar(bool),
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
    /// Word Suggestions (`predict.rs`).
    WordSuggestions(bool),
    /// Security's Invisible Characters.
    InvisibleChars(bool),
    /// Security's Suspicious Files.
    SuspiciousFiles(bool),
    StripMetadata(bool),
    AnonymousNames(bool),
    /// Security's Link Scams.
    ScamLinks(bool),
    /// Security's Encrypted Messages.
    EncryptedMessages(bool),
    /// Security's App Lock, and how long without use before it locks.
    AppLock(bool),
    /// Security's Private Bookmarks.
    PrivateBookmarks(bool),
    /// Security's OpSec Autocorrect.
    Opsec(bool),
    CleanDelete(bool),
    /// Security's Encrypted Archives.
    EncryptedArchives(bool),
    /// Security's Anon.li Drop, its key and its drops' days.
    AnonLi(bool),
    AnonLiKey(String),
    AnonLiDays(usize),
    AppLockAfter(usize),
    SendQueue(bool),
    OriginalImages(bool),
    ReverseImageSearch(bool),
    SaveAllAttachments(bool),
    ZipPreview(bool),
    PdfPreview(bool),
    LinkCheck(bool),
    PictureInPicture(bool),
    SplitFiles(bool),
    AccountWindows(bool),
    RevealLinks(bool),
    LongAsFile(bool),
    StreamPeek(bool),
    QuoteImage(bool),
    TimedMessages(bool),
    TimedAfter(usize),
    /// The plug-ins for writing and messages (`composing.rs`).
    Composing(composing::Setting),
    /// The composer plug-ins from Testcord's list (`compose_plus.rs`).
    ComposePlus(compose_plus::Setting),
    /// Secret Guard, Undo Send and Confirm Mass Mentions
    /// (`sendguard_settings.rs`).
    Sendguard(sendguard_settings::Setting),
    /// The small plug-ins of `chat_extras_page.rs`.
    ChatExtras(chat_extras_page::Setting),
    /// Quick Delete, Send Timestamps and Game Activity Toggle
    /// (`quick_tools.rs`).
    QuickTools(quick_tools::Setting),
    /// The profile and people plug-ins (`profile_plugins.rs`).
    ProfilePlugins(profile_plugins::Setting),
    /// The people plug-ins kept on this PC (`people_plus.rs`).
    PeoplePlus(people_plus::Setting),
    /// Status Alerts and Local Edits (`localedit.rs`).
    LocalEdit(localedit::Setting),
    /// The message and server plug-ins (`server_plugins.rs`).
    ServerPlugins(server_plugins::Setting),
    /// Portable mode: the data folder beside the program, from the next start.
    MakePortable,
    LocalDecoration(bool),
    /// LarpCord, and its pencil on the title bar (`larpcord.rs`).
    LarpCord(bool),
    LarpCordButton(bool),
    /// Anti Antilog, with Message Logger.
    AntiAntilog(bool),
    /// Context Larp (`larpcord::joke_rows`).
    ContextLarp(bool),
    RoleColorsEverywhere(bool),
    /// Messages' Code block colours and Markdown Tables.
    CodeColours(bool),
    MarkdownTables(bool),
    /// Show Me Your Name, and its format by its place in
    /// `name_tags::NAME_FORMATS`.
    ShowMeYourName(bool),
    NameFormat(usize),
    RolesInChat(bool),
    /// Staff Tags, and one of the staff it marks by its place: the owner,
    /// administrators, moderators.
    StaffTags(bool),
    StaffShown(usize, bool),
    MessagePreview(bool),
    VoiceNarrator(bool),
    VoiceStats(bool),
    AutoZip(bool),
    AutoZipTypes(String),
    FileHosts(bool),
    FileHost(usize),
    MessageLoggerOwn(bool),
    /// One of Message Logger's log's settings.
    MessageLog(crate::message_log::Setting),
    /// Backy Scanner's Send Trail and Backy activity (`backy.rs`).
    Backy(crate::backy::Setting),
    /// Security's Hardening (`hardening.rs`).
    Hardening(crate::hardening::Setting),
    PlatformIndicators(bool),
    /// Emulate Platforms' switch: on says this computer's own system until
    /// another platform is chosen, off says none.
    EmulatePlatforms(bool),
    EmulatedPlatform(usize),
    AntiDisconnect(bool),
    RejoinVoice(bool),
    FollowVoice(bool),
    AutoUnmute(bool),
    KeepNickname(bool),
    AntiGroupCall(bool),
    /// Extra Features' audio and video.
    ScreenShareAlert(bool),
    SilentCalls(bool),
    VirtualCamera(bool),
    UnlockEmbeds(bool),
    CopyAnything(bool),
    VoiceWatch(bool),
    /// Call Timer, Voice Channel Search, Friends in Voice and VC Panel
    /// Settings: the window's alone.
    CallTimer(bool),
    VoiceChannelSearch(bool),
    FriendsInVoice(bool),
    VcPanelSettings(bool),
    VideoDownload(bool),
    NewChannelAlerts(bool),
    HiddenFlags(bool),
    FakeTyping(bool),
    NameHistory(bool),
    LocalNicknames(bool),
    MarkUsers(bool),
    SoundboardEverywhere(bool),
    BulkActions(bool),
    FreeVoiceActivity(bool),
    StreamBitrateOn(bool),
    StreamBitrate(u32),
    StreamPreviewOn(bool),
    StreamPreview(Option<String>),
    SoundPad(bool),
    StatusCycler(bool),
    TypingFriends(bool),
    /// Hide Servers: on, its folder at the rail's end, and a server shown
    /// again by its id.
    HideServers(bool),
    HiddenServersFolder(bool),
    /// Folds a section of Plugins shut, or opens it, by its key.
    FoldPluginGroup(&'static str),
    ShowServer(String),
    /// Server Pinner: on, and a server unpinned by its id.
    ServerPinner(bool),
    UnpinServer(String),
    /// Unread Count Badge: on, and counting in muted servers too.
    UnreadCountBadge(bool),
    UnreadCountMuted(bool),
    MessagePeek(bool),
    UserVoiceShow(bool),
    ChannelGallery(bool),
    MediaWall(bool),
    MissedPanel(bool),
    AutoTranslate(bool),
    /// Auto Translate's people, as written.
    AutoTranslatePeople(String),
    /// Testcord 68-124: switches that need only to be kept (`Tc`), those
    /// whose text is laid out again (`TcRows`), and the lists written.
    Tc(TcSwitch, bool),
    QuickReactions(String),
    ContentWarned(String),
    UrlPatterns(String),
    EmojiWhitelist(String),
    FloatingNotes(bool),
    /// Pop Out Chat (`chatwin_page.rs`).
    ChatWin(chatwin_page::Setting),
    FunCommands(bool),
    SentFromMyUname(bool),
    KeyboardSounds(bool),
    /// Keyboard Sounds' switch, by its place in `Switch::ALL`.
    KeyboardSwitch(usize),
    /// Keyboard Sounds' volume in percent, and whether it's let go of (kept
    /// and heard).
    KeyboardVolume(u32, bool),
    Moyai(bool),
    SoundTriggers(bool),
    Animalese(bool),
    Husk(bool),
    Snowfall(bool),
    CursorBuddy(bool),
    Ghosted(bool),
    SoundTriggerWords(String),
    HuskEmoji(String),
    PunishmentCommands(bool),
    BetterBanReasons(bool),
    FastDeleteChannels(bool),
    VoiceChatUtilities(bool),
    StaffScanner(bool),
    PunishPrefix(String),
    BanReasons(String),
    /// Client Side Block: on, and its ids as written.
    ClientBlock(bool),
    ClientBlocked(String),
    FastPfp(bool),
    BlurNsfw(bool),
    OpenInApp(bool),
    ForceMono(bool),
    SoloAudio(bool),
    SoloPeople(String),
    UniversalVolume(bool),
    UniversalVolumeLevel(u32),
    StereoGuard(bool),
    IgnoreCalls(bool),
    IgnoredCallers(String),
    CameraSounds(bool),
    FakeMuteDetector(bool),
    DisableCameras(bool),
    VoiceDoubleClick(bool),
    FullAvatarTiles(bool),
    ClickToUnmute(bool),
    RandomVoice(bool),
    MicTestButton(bool),
    RecordMic(bool),
    BiggerStreamPreview(bool),
    VoiceButtons(bool),
    /// One of Testcord's small plugins on or off, and its text
    /// (`ui_tweaks.rs`).
    UiTweak(backcord_core::tweaks::Tweak, bool),
    UiTweakText(backcord_core::tweaks::Tweak, String),
    GifCollections(bool),
    FavoriteMedia(bool),
    OfficePreview(bool),
    /// External Upload's own host: one of its fields (0 address, 1
    /// Authorization, 2 file field, 3 link path) as typed.
    FileHostCustom(usize, String),
    FixFileExtensions(bool),
    CopyFileContents(bool),
    VoiceDownload(bool),
    ImageFilename(bool),
    NoMosaic(bool),
    GifTransfer(bool),
    HideMedia(bool),
    /// Sticker Blocker: on, and its stickers as written.
    StickerBlocker(bool),
    BlockedStickers(String),
    /// Trigger Warning: on, and its words as written.
    TriggerWarning(bool),
    TriggerWords(String),
    Modes(bool),
    ProfileSets(bool),
    StatusPresets(bool),
    /// Timezones: on, and its lines as written.
    Timezones(bool),
    UserTimezones(String),
    /// Custom User Colors: on, and its lines as written.
    CustomUserColors(bool),
    UserColors(String),
    InstantScreenshare(bool),
    EmbeddedUrls(bool),
    ServerInfo(bool),
    /// Block Keywords: on, and its words as written.
    BlockKeywords(bool),
    BlockedWords(String),
    NewUserIndicator(bool),
    MuteAllServers(bool),
    StatusCyclerMinutes(u64),
    StatusCyclerRemove(usize),
    SoundPadAdd(Vec<std::path::PathBuf>),
    SoundPadRemove(usize),
    RoomMode(bool),
    SummonHenchmen(bool),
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
    /// Music Rich Presence: on or off, its service, its username (0) or
    /// Last.fm's key (1), and whether Spotify's song goes first.
    MusicPresence(bool),
    MusicPresenceService(u8),
    MusicPresenceText(usize, String),
    MusicPresenceSpotifyFirst(bool),
    MessageLinkPreviews(bool),
    /// Play videos in messages turned on or off.
    WebVideos(bool),
    RelationshipNotifier(bool),
    /// One of Relationship Notifier's removals, by its place in its dialog.
    RelationshipKind(usize, bool),
    /// Questify on or off, and a change to its settings.
    Questify(bool),
    QuestifySet(questify::QuestifyChange),
    /// BadgeFarmer on or off, and something done in its dialog.
    BadgeFarmer(bool),
    BadgeFarm(backcord_core::application::FarmInput),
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
    /// A house, Nitro level or boost level Badge Spoofer shows ticked or
    /// not, by its place in its list.
    SpoofedHouse(usize, bool),
    SpoofedNitro(usize, bool),
    SpoofedBoost(usize, bool),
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
    StreamProofPrivate(bool),
    ShrinkFiles(bool),
    StreamProofQuiet(bool),
    StreamProofBlur(bool),
    StreamProofAuto(bool),
    StreamProofPrograms(bool),
    /// Keep Awake in Calls, and whether the display stays on too.
    SysplusKeepAwake(bool),
    SysplusAwakeDisplay(bool),
}
}

/// My account's and the Discord page's buttons.
#[derive(Clone, Debug)]
pub enum AccountEvent {
    Reconnect,
    CustomStatus,
    /// Asks what goes with the account, or, off, stays signed in.
    AskSignOut(bool),
    /// Signs out, keeping what's kept of the account here (true) or
    /// deleting it.
    SignOut(bool),
    Unlink,
    Unblock(String),
    MoreBlocked,
    /// The blocked accounts' search, as typed.
    BlockedSearch(String),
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
    /// Status while playing, on or off, and the status it sets, by its
    /// place in `application::STATUSES_WHILE_PLAYING`.
    StatusWhilePlaying(bool),
    PlayingStatus(usize),
    /// Ignore Activities: a game or activity, by name, shown or not.
    ShowActivity(String, bool),
    /// Only the games and activities turned on show.
    OnlyAllowed(bool),
    /// Per-game settings: on or off; a game added by name, its choices opened
    /// or closed, changed, or taken away with the game, by its place.
    PerGame(bool),
    AddRule(String),
    OpenRule(Option<usize>),
    Rule(usize, crate::game_rules::Change),
    RemoveRule(usize),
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
                let animate = ANIMATES[index.min(ANIMATES.len() - 1)];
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
                cx.keep("show_reactions", on);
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
            Pref::FoldBlocks(on) => {
                prefs.fold_blocks = Some(on);
                cx.keep("fold_blocks", on);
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
            Pref::SearchHere(on) => {
                prefs.search_here = Some(on);
                backcord_core::extras::set_search_here(on);
                cx.keep("search_here", on);
            }
            Pref::SearchFilesHere(on) => {
                prefs.search_files_here = Some(on);
                backcord_core::extras::set_search_files_here(on);
                cx.keep("search_files_here", on);
            }
            Pref::PinForMe(on) => {
                prefs.pin_for_me = Some(on);
                backcord_core::extras::set_pin_for_me(on);
                cx.keep("pin_for_me", on);
            }
            Pref::BookmarkFolders(on) => {
                prefs.bookmark_folders = Some(on);
                backcord_core::extras::set_bookmark_folders(on);
                cx.keep("bookmark_folders", on);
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
            Pref::NotifyPlugin(setting) => notify_plugins::set(setting, cx),
            Pref::Tweak(setting) => {
                self.open = None;
                tweaks::set(setting, cx);
            }
            Pref::Access(setting) => accessibility::set(setting, cx),
            Pref::Risky(setting) => risky_plugins::set(setting, cx),
            Pref::Look(setting) => look_plugins::set(setting, cx),
            batch @ plugin_batches!(any_batch Pref) => batches::set(batch, cx),
            Pref::Tools(setting) => tool_plugins::set(setting, cx),
            Pref::AutoPurge(setting) => purge_plugins::set(setting, cx),
            Pref::Presence(setting) => presence_plugins::set(setting, cx),
            Pref::GameMode(on) => {
                prefs.game_mode = Some(on);
                cx.keep("game_mode", on);
            }
            Pref::DiscordPages(on) => {
                prefs.discord_pages = Some(on);
                cx.keep("discord_pages", on);
                backcord_core::discord::allow_discord_pages(on);
            }
            Pref::DisconnectProgram(id) => {
                backcord_core::backcord_discord::rpc_access::disconnect(id);
            }
            Pref::ForgetInviter(id) => {
                prefs.rpc_inviters.remove(&id);
                backcord_core::discord::set_inviters(prefs.rpc_inviters.keys().cloned());
                cx.keep("rpc_inviters", &cx.layout.prefs.rpc_inviters);
            }
            Pref::ForgetActivity(key) => {
                prefs.activity_grants.remove(&key);
                cx.keep("activity_grants", &cx.layout.prefs.activity_grants);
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
                keep_presets(cx, &[]);
            }
            Pref::DeletePreset => {
                let voice = &mut cx.layout.voice;
                let mut let_go = Vec::new();
                if let Some(index) = voice.sound_preset.take()
                    && index < voice.sound_presets.len()
                {
                    let preset = voice.sound_presets.remove(index);
                    let_go.extend(preset.files.into_values().map(|kept| kept.file));
                }
                keep_presets(cx, &let_go);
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
                    let let_go = preset.files.remove(&sound).map(|kept| kept.file);
                    keep_presets(cx, let_go.as_slice());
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
                let value = value.min(100) as u8;
                if value == sound.default_percent() {
                    each.remove(&sound);
                } else {
                    each.insert(sound, value);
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
            Pref::CustomIcon(path) => {
                prefs.custom_icon.clone_from(&path);
                cx.keep("custom_icon", path);
            }
            Pref::DataSaver(on) => {
                prefs.data_saver = Some(on);
                backcord_core::data_saver::set(on);
                cx.keep("data_saver", on);
            }
            Pref::BatteryMode(on) => {
                prefs.battery_mode = Some(on);
                cx.keep("battery_mode", on);
            }
            Pref::SlowFrames(on) => {
                prefs.slow_frames = Some(on);
                backcord_core::slow_frames::set_on(on);
                cx.keep("slow_frames", on);
            }
            Pref::TrimMemory(on) => {
                prefs.trim_memory = Some(on);
                cx.keep("trim_memory", on);
            }
            Pref::SettingsCopies(on) => {
                prefs.settings_copies = Some(on);
                cx.keep("settings_copies", on);
                if on {
                    crate::settings::backup::copies::each_day(cx.client.root());
                } else {
                    crate::settings::backup::copies::no_day();
                }
            }
            Pref::GpuLowPower(on) => {
                prefs.gpu_low_power = Some(on);
                cx.keep("gpu_low_power", on);
            }
            Pref::GpuRendering(on) => {
                prefs.gpu_rendering = Some(on);
                // Chosen by the person, the failures before don't count.
                let failed = prefs.gpu_failures.take().is_some();
                cx.keep("gpu_rendering", on);
                if failed {
                    cx.keep("gpu_failures", None::<u8>);
                }
            }
            Pref::GpuEncoding(on) => {
                cx.layout.voice.gpu_encoding = Some(on);
                backcord_core::stream_worker::set_hardware_encoding(on);
                cx.keep("gpu_encoding", on);
            }
            Pref::GpuDecoding(on) => {
                cx.layout.voice.gpu_decoding = Some(on);
                backcord_core::stream_worker::set_hardware_decoding(Some(on));
                cx.keep("gpu_decoding", on);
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
            // Its files go on a thread of their own.
            Pref::ClearMedia => drop(backcord_core::media_cache::clear()),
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
            Pref::UpdateGoesBack(on) => {
                prefs.update_goes_back = on;
                cx.keep("update_goes_back", on);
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
            Pref::ReduceMotion(on) => {
                prefs.reduce_motion = Some(on);
                backcord_iced_kit::widgets::motion::set_reduce_motion(on);
                cx.keep("reduce_motion", on);
            }
            Pref::SmallerPreviews(on) => {
                prefs.smaller_previews = Some(on);
                backcord_core::backcord_discord::message::set_smaller_previews(on);
                cx.keep("smaller_previews", on);
            }
            Pref::DetailedLogs(on) => {
                prefs.detailed_logs = Some(on);
                backcord_core::logging::set_detailed(on);
                cx.keep("detailed_logs", on);
            }
            Pref::PhoenixAnimations(on) => {
                prefs.phoenix_animations = Some(on);
                backcord_iced_kit::widgets::motion::set_phoenix(on);
                cx.keep("phoenix_animations", on);
            }
            Pref::MenuMotion(on) => {
                prefs.menu_motion = Some(on);
                backcord_iced_kit::widgets::motion::set_menus(on);
                cx.keep("menu_motion", on);
            }
            Pref::MotionSpeed(place) => {
                prefs.motion_speed = Some(place);
                backcord_iced_kit::widgets::motion::set_speed(
                    backcord_iced_kit::widgets::motion::Speed::at(Some(place)),
                );
                cx.keep("motion_speed", place);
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
                // 0 is off, as the slider's start says.
                let percent = value.min(100) as u8;
                prefs.avatar_neon_glow = Some(percent);
                if done {
                    cx.keep("avatar_neon_glow", percent);
                }
            }
            Pref::NeonIconsGlow(value, done) => {
                // 0 is off, as the slider's start says.
                let percent = value.min(100) as u8;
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
            Pref::GlassOpacity(value, done) => {
                // It may be under the least: the "3" typed of "30" stays for
                // the "0" to follow, and `glass_opacity` holds it. Let go
                // of, the slider keeps no less than the least.
                let percent = (value.min(100) as u8).min(crate::look_extras::GLASS_MOST);
                prefs.glass_opacity = Some(percent);
                if done {
                    cx.keep("glass_opacity", percent);
                }
                cx.request(Request::Changed(if done {
                    Shown::Theme
                } else {
                    Shown::ThemeMoves
                }));
            }
            Pref::GlassBlur(value, done) => {
                let level = value.min(100) as u8;
                // The desktop is asked for another backdrop only as the blur
                // comes or goes, not at each step of the drag.
                let turned = (crate::look_extras::glass_blur(prefs) > 0) != (level > 0);
                prefs.glass_blur = Some(level);
                if done {
                    cx.keep("glass_blur", level);
                }
                cx.request(Request::Changed(if done || turned {
                    Shown::Glass
                } else {
                    Shown::ThemeMoves
                }));
            }
            Pref::Corners(value, done) => {
                let percent = value.min(200) as u8;
                prefs.corners = Some(percent);
                crate::set_corners(u32::from(percent));
                if done {
                    cx.keep("corners", percent);
                }
            }
            Pref::Round(value, done) => {
                let percent = value.min(100) as u8;
                prefs.round = Some(percent);
                crate::set_rounds(u32::from(percent));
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
            Pref::PerfBar(on) => {
                prefs.perf_bar = Some(on);
                cx.keep("perf_bar", on);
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
            Pref::ShrinkFiles(on) => {
                prefs.shrink_files = Some(on);
                cx.keep("shrink_files", on);
            }
            Pref::StreamProofPrivate(on) => {
                prefs.stream_proof_private = Some(on);
                cx.keep("stream_proof_private", on);
            }
            Pref::StreamProofQuiet(on) => {
                prefs.stream_proof_quiet = Some(on);
                cx.keep("stream_proof_quiet", on);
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
            Pref::StreamProofPrograms(on) => {
                prefs.stream_proof_programs = Some(on);
                cx.keep("stream_proof_programs", on);
                cx.request(Request::StreamProof);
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
            Pref::AnonLi(on) => {
                prefs.anonli = Some(on);
                cx.keep("anonli", on);
            }
            Pref::AnonLiKey(key) => {
                prefs.anonli_api_key = Some(key.clone());
                cx.keep("anonli_api_key", key);
            }
            Pref::AnonLiDays(index) => {
                prefs.anonli_days = Some(index);
                cx.keep("anonli_days", index);
            }
            Pref::EncryptedArchives(on) => {
                prefs.encrypted_archives = Some(on);
                backcord_core::security::set_encrypted_archives(on);
                cx.keep("encrypted_archives", on);
            }
            Pref::CleanDelete(on) => {
                prefs.clean_delete = Some(on);
                backcord_core::security::set_clean_delete(on);
                cx.keep("clean_delete", on);
            }
            Pref::Opsec(on) => {
                prefs.opsec = Some(on);
                backcord_core::security::set_opsec(on);
                cx.keep("opsec", on);
            }
            Pref::PrivateBookmarks(on) => {
                prefs.private_bookmarks = Some(on);
                backcord_core::security::set_private_bookmarks(on);
                cx.keep("private_bookmarks", on);
            }
            // With a password, turning it off asks for it (`app_lock.rs`).
            Pref::AppLock(false)
                if prefs.app_lock == Some(true) && prefs.app_lock_password_hash.is_some() => {}
            Pref::AppLock(on) => {
                prefs.app_lock = Some(on);
                cx.keep("app_lock", on);
                crate::layout::keep_lock(cx.client.root());
            }
            Pref::AppLockAfter(index) => {
                prefs.app_lock_after = Some(index);
                cx.keep("app_lock_after", index);
            }
            Pref::EncryptedMessages(on) => {
                prefs.encrypted_messages = Some(on);
                backcord_core::security::set_encrypted_messages(on);
                cx.keep("encrypted_messages", on);
                cx.dispatch(Action::RenderAgain);
            }
            Pref::ScamLinks(on) => {
                prefs.scam_links = Some(on);
                backcord_core::security::set_scam_links(on);
                cx.keep("scam_links", on);
                cx.dispatch(Action::RenderAgain);
            }
            Pref::SuspiciousFiles(on) => {
                prefs.suspicious_files = Some(on);
                backcord_core::security::set_file_warnings(on);
                cx.keep("suspicious_files", on);
            }
            Pref::StripMetadata(on) => {
                prefs.strip_metadata = Some(on);
                backcord_core::security::set_strip_metadata(on);
                cx.keep("strip_metadata", on);
            }
            Pref::AnonymousNames(on) => {
                prefs.anonymous_names = Some(on);
                backcord_core::security::set_anonymous_names(on);
                cx.keep("anonymous_names", on);
            }
            Pref::InvisibleChars(on) => {
                prefs.invisible_chars = Some(on);
                backcord_core::security::set_strip_invisible(on);
                cx.keep("invisible_chars", on);
            }
            Pref::WordSuggestions(on) => {
                prefs.word_suggestions = Some(on);
                cx.keep("word_suggestions", on);
            }
            Pref::SplitLongMessages(on) => {
                prefs.split_long_messages = Some(on);
                backcord_core::extras::set_split_long(on);
                cx.keep("split_long_messages", on);
            }
            Pref::OriginalImages(on) => {
                prefs.original_images = Some(on);
                backcord_core::extras::set_original_images(on);
                cx.keep("original_images", on);
            }
            Pref::ReverseImageSearch(on) => {
                prefs.reverse_image_search = Some(on);
                backcord_core::extras::set_reverse_image_search(on);
                cx.keep("reverse_image_search", on);
            }
            Pref::SaveAllAttachments(on) => {
                prefs.save_all_attachments = Some(on);
                backcord_core::extras::set_save_all_attachments(on);
                cx.keep("save_all_attachments", on);
            }
            Pref::ZipPreview(on) => {
                prefs.zip_preview = Some(on);
                backcord_core::extras::set_zip_preview(on);
                cx.keep("zip_preview", on);
            }
            Pref::PictureInPicture(on) => {
                prefs.picture_in_picture = Some(on);
                backcord_core::extras::set_picture_in_picture(on);
                cx.keep("picture_in_picture", on);
            }
            Pref::LinkCheck(on) => {
                prefs.link_check = Some(on);
                backcord_core::extras::set_link_check(on);
                cx.keep("link_check", on);
            }
            Pref::PdfPreview(on) => {
                prefs.pdf_preview = Some(on);
                backcord_core::extras::set_pdf_preview(on);
                cx.keep("pdf_preview", on);
            }
            Pref::MessagePreview(on) => {
                prefs.message_preview = Some(on);
                backcord_core::extras::set_message_preview(on);
                cx.keep("message_preview", on);
            }
            Pref::VoiceNarrator(on) => {
                prefs.voice_narrator = Some(on);
                backcord_core::extras::set_voice_narrator(on);
                cx.keep("voice_narrator", on);
            }
            Pref::VoiceStats(on) => {
                prefs.voice_stats = Some(on);
                backcord_core::extras::set_voice_stats(on);
                cx.keep("voice_stats", on);
            }
            Pref::LocalDecoration(on) => {
                prefs.local_decoration_on = Some(on);
                apply_local_decoration(prefs);
                cx.keep("local_decoration_on", on);
            }
            Pref::LarpCord(on) => {
                prefs.larpcord = Some(on);
                cx.keep("larpcord", on);
                // Shown or not as Stream Proof says now.
                cx.request(Request::StreamProof);
            }
            Pref::LarpCordButton(on) => {
                prefs.larpcord_button = Some(on);
                cx.keep("larpcord_button", on);
            }
            Pref::ContextLarp(on) => {
                prefs.context_larp = Some(on);
                cx.keep("context_larp", on);
            }
            Pref::RoleColorsEverywhere(on) => {
                prefs.role_colors_everywhere = Some(on);
                backcord_core::extras::set_role_colors_everywhere(on);
                cx.keep("role_colors_everywhere", on);
                cx.dispatch(Action::RenderAgain);
            }
            Pref::CodeColours(on) => {
                prefs.code_colours = Some(on);
                crate::highlight::set_on(on);
                cx.keep("code_colours", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::MarkdownTables(on) => {
                prefs.markdown_tables = Some(on);
                crate::markdown::set_tables(on);
                cx.keep("markdown_tables", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::ShowMeYourName(on) => {
                prefs.show_me_your_name = Some(on);
                cx.keep("show_me_your_name", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::NameFormat(index) => {
                prefs.name_format = Some(index);
                cx.keep("name_format", index);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::RolesInChat(on) => {
                prefs.roles_in_chat = Some(on);
                cx.keep("roles_in_chat", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::StaffTags(on) => {
                prefs.staff_tags = Some(on);
                cx.keep("staff_tags", on);
                cx.request(Request::Changed(Shown::Rows));
                cx.request(Request::Changed(Shown::Roster));
            }
            Pref::StaffShown(index, on) => {
                let (kept, key) = match index {
                    0 => (&mut prefs.staff_owner, "staff_owner"),
                    1 => (&mut prefs.staff_admin, "staff_admin"),
                    _ => (&mut prefs.staff_moderator, "staff_moderator"),
                };
                *kept = Some(on);
                cx.keep(key, on);
                cx.request(Request::Changed(Shown::Rows));
                cx.request(Request::Changed(Shown::Roster));
            }
            Pref::MakePortable => {
                let root = cx.client.root();
                crate::layout::flush(root);
                // A secret just typed, which the file may not have yet: the
                // copy gets it too, sealed as BACKCORD closes.
                let held = crate::layout::held_back(root);
                let file = crate::layout::bytes_on_disk(root).ok().flatten();
                let made = backcord_core::make_portable(root);
                if let Some(request) = once_portable(&made) {
                    cx.request(request);
                }
                match made {
                    Ok(folder) => {
                        crate::layout::carry_held(&folder, held, file.as_deref());
                        tracing::info!(folder = %folder.display(), "BACKCORD restarts as portable");
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not make BACKCORD portable"
                        );
                        cx.dispatch(Action::Notice(
                        backcord_iced_kit::i18n::tr("BACKCORD couldn't be made portable. Check that the disk has room, then try again.")
                            .to_owned(),
                    ));
                    }
                }
            }
            Pref::AccountWindows(on) => {
                prefs.account_windows = Some(on);
                backcord_core::extras::set_account_windows(on);
                cx.keep("account_windows", on);
            }
            Pref::RevealLinks(on) => {
                prefs.reveal_links = Some(on);
                backcord_core::extras::set_reveal_links(on);
                cx.keep("reveal_links", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::LongAsFile(on) => {
                prefs.long_as_file = Some(on);
                backcord_core::extras::set_long_as_file(on);
                cx.keep("long_as_file", on);
            }
            Pref::StreamPeek(on) => {
                prefs.stream_peek = Some(on);
                backcord_core::extras::set_stream_peek(on);
                cx.keep("stream_peek", on);
            }
            Pref::QuoteImage(on) => {
                prefs.quote_image = Some(on);
                backcord_core::extras::set_quote_image(on);
                cx.keep("quote_image", on);
            }
            Pref::Composing(setting) => composing::change(&mut self.composing, setting, cx),
            Pref::ComposePlus(setting) => {
                compose_plus::change(&mut self.saved_replies, setting, cx);
            }
            Pref::Sendguard(setting) => sendguard_settings::change(setting, cx),
            Pref::ChatExtras(setting) => chat_extras_page::change(setting, cx),
            Pref::QuickTools(setting) => quick_tools::change(setting, cx),
            Pref::ChatWin(setting) => chatwin_page::change(setting, cx),
            Pref::ProfilePlugins(setting) => profile_plugins::change(setting, cx),
            Pref::PeoplePlus(setting) => people_plus::change(setting, cx),
            Pref::LocalEdit(setting) => localedit::set(setting, cx),
            Pref::ServerPlugins(setting) => server_plugins::change(setting, cx),
            Pref::TimedMessages(on) => {
                prefs.timed_messages = Some(on);
                timed_messages(prefs);
                cx.keep("timed_messages", on);
            }
            Pref::TimedAfter(index) => {
                prefs.timed_after = Some(index);
                timed_messages(prefs);
                cx.keep("timed_after", index);
            }
            Pref::SplitFiles(on) => {
                prefs.split_files = Some(on);
                backcord_core::extras::set_split_files(on);
                cx.keep("split_files", on);
            }
            Pref::AutoZip(on) => {
                prefs.auto_zip = Some(on);
                backcord_core::extras::set_auto_zip(
                    on,
                    prefs
                        .auto_zip_types
                        .as_deref()
                        .unwrap_or(backcord_core::extras::AUTO_ZIP_DEFAULT),
                );
                cx.keep("auto_zip", on);
            }
            Pref::AutoZipTypes(list) => {
                backcord_core::extras::set_auto_zip(prefs.auto_zip.unwrap_or(false), &list);
                prefs.auto_zip_types = Some(list.clone());
                cx.keep("auto_zip_types", list);
            }
            Pref::FileHosts(on) => {
                prefs.file_hosts = Some(on);
                cx.keep("file_hosts", on);
            }
            Pref::FileHost(index) => {
                prefs.file_host = Some(index);
                cx.keep("file_host", index);
            }
            Pref::SendQueue(on) => {
                prefs.send_queue = Some(on);
                backcord_core::extras::set_send_queue(on);
                cx.keep("send_queue", on);
            }
            Pref::MessageLogger(on) => {
                prefs.message_logger = Some(on);
                backcord_core::extras::set_message_logger(on);
                cx.keep("message_logger", on);
            }
            Pref::AntiAntilog(on) => {
                prefs.anti_antilog = Some(on);
                backcord_core::extras::set_anti_antilog(on);
                cx.keep("anti_antilog", on);
            }
            Pref::MessageLoggerOwn(on) => {
                prefs.message_logger_own = Some(on);
                backcord_core::extras::set_log_own(on);
                cx.keep("message_logger_own", on);
            }
            Pref::MessageLog(setting) => crate::message_log::set(setting, cx),
            Pref::Backy(setting) => crate::backy::set(setting, cx),
            Pref::Hardening(setting) => crate::hardening::set(setting, cx),
            Pref::PlatformIndicators(on) => {
                prefs.show_platforms = Some(on);
                cx.keep("show_platforms", on);
            }
            Pref::EmulatePlatforms(on) => {
                let chosen = prefs.emulated_platform.filter(|chosen| *chosen != 0);
                // The one chosen is kept for when it's turned on again.
                let last = chosen.or(prefs.emulated_platform_last);
                let index = if on {
                    last.unwrap_or_else(extras::own_platform)
                } else {
                    0
                };
                prefs.emulated_platform = Some(index);
                prefs.emulated_platform_last = last;
                crate::settings::emulate_platform(prefs);
                cx.keep("emulated_platform", index);
                cx.keep("emulated_platform_last", last);
            }
            Pref::EmulatedPlatform(index) => {
                prefs.emulated_platform = Some(index);
                crate::settings::emulate_platform(prefs);
                cx.keep("emulated_platform", index);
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
            Pref::SummonHenchmen(on) => {
                prefs.summon_henchmen = Some(on);
                let toggle = backcord_core::application::HenchInput::Toggle {
                    skip: prefs.henchmen_skip.clone(),
                    stay: prefs.henchmen_stay,
                    camera: prefs.henchmen_camera,
                    live: prefs.henchmen_live,
                    voice_status: prefs.henchmen_voice_status,
                };
                cx.keep("summon_henchmen", on);
                // Turned off, those summoned go: its button is gone.
                if !on && cx.client.state().henchmen.on {
                    cx.client
                        .dispatch(backcord_core::application::Action::Henchmen(toggle));
                }
            }
            Pref::ScreenShareAlert(on) => {
                prefs.screen_share_alert = Some(on);
                apply_av(prefs);
                cx.keep("screen_share_alert", on);
            }
            Pref::FreeVoiceActivity(on) => {
                prefs.free_voice_activity = Some(on);
                apply_av(prefs);
                cx.keep("free_voice_activity", on);
            }
            Pref::BulkActions(on) => {
                prefs.bulk_actions = Some(on);
                cx.keep("bulk_actions", on);
            }
            Pref::SoundboardEverywhere(on) => {
                prefs.soundboard_everywhere = Some(on);
                apply_av(prefs);
                cx.keep("soundboard_everywhere", on);
            }
            Pref::LocalNicknames(on) => {
                prefs.local_nicknames = Some(on);
                apply_av(prefs);
                cx.keep("local_nicknames", on);
                cx.dispatch(Action::RenderAgain);
            }
            Pref::MarkUsers(on) => {
                prefs.mark_users = Some(on);
                apply_av(prefs);
                cx.keep("mark_users", on);
                cx.dispatch(Action::RenderAgain);
            }
            Pref::NameHistory(on) => {
                prefs.name_history = Some(on);
                apply_av(prefs);
                cx.keep("name_history", on);
            }
            Pref::FakeTyping(on) => {
                prefs.fake_typing = Some(on);
                apply_av(prefs);
                cx.keep("fake_typing", on);
            }
            Pref::HiddenFlags(on) => {
                prefs.hidden_flags = Some(on);
                apply_av(prefs);
                cx.keep("hidden_flags", on);
            }
            Pref::NewChannelAlerts(on) => {
                prefs.new_channel_alerts = Some(on);
                apply_av(prefs);
                cx.keep("new_channel_alerts", on);
            }
            Pref::VideoDownload(on) => {
                prefs.video_download = Some(on);
                apply_av(prefs);
                cx.keep("video_download", on);
            }
            Pref::VoiceWatch(on) => {
                prefs.voice_watch = Some(on);
                apply_av(prefs);
                cx.keep("voice_watch", on);
            }
            Pref::CallTimer(on) => {
                prefs.call_timer = Some(on);
                cx.keep("call_timer", on);
            }
            Pref::VoiceChannelSearch(on) => {
                prefs.voice_channel_search = Some(on);
                cx.keep("voice_channel_search", on);
            }
            Pref::FriendsInVoice(on) => {
                prefs.friends_in_voice = Some(on);
                cx.keep("friends_in_voice", on);
            }
            Pref::VcPanelSettings(on) => {
                prefs.vc_panel_settings = Some(on);
                cx.keep("vc_panel_settings", on);
            }
            Pref::CopyAnything(on) => {
                prefs.copy_anything = Some(on);
                apply_av(prefs);
                cx.keep("copy_anything", on);
            }
            Pref::UnlockEmbeds(on) => {
                prefs.unlock_embeds = Some(on);
                apply_av(prefs);
                cx.keep("unlock_embeds", on);
            }
            Pref::VirtualCamera(on) => {
                prefs.virtual_camera = Some(on);
                extras::apply_virtual_camera(cx);
                cx.keep("virtual_camera", on);
            }
            Pref::SilentCalls(on) => {
                prefs.silent_calls = Some(on);
                apply_av(prefs);
                cx.keep("silent_calls", on);
            }
            Pref::StreamBitrateOn(on) => {
                prefs.stream_bitrate_on = Some(on);
                prefs.stream_bitrate.get_or_insert(10);
                apply_av(prefs);
                cx.keep("stream_bitrate_on", on);
            }
            Pref::StreamBitrate(mbps) => {
                prefs.stream_bitrate = Some(mbps);
                apply_av(prefs);
                cx.keep("stream_bitrate", mbps);
            }
            Pref::StreamPreviewOn(on) => {
                prefs.custom_stream_preview_on = Some(on);
                apply_av(prefs);
                cx.keep("custom_stream_preview_on", on);
            }
            Pref::StreamPreview(path) => {
                prefs.custom_stream_preview.clone_from(&path);
                apply_av(prefs);
                cx.keep("custom_stream_preview", path);
            }
            Pref::TypingFriends(on) => {
                prefs.typing_friends = Some(on);
                apply_av(prefs);
                cx.keep("typing_friends", on);
            }
            Pref::HideServers(on) => {
                prefs.hide_servers = Some(on);
                cx.keep("hide_servers", on);
                cx.request(Request::Changed(Shown::Lists));
            }
            Pref::FoldPluginGroup(key) => {
                let folded = &mut prefs.folded_plugin_groups;
                if let Some(at) = folded.iter().position(|one| one == key) {
                    folded.remove(at);
                } else {
                    folded.push(key.to_owned());
                }
                let folded = folded.clone();
                cx.keep("folded_plugin_groups", folded);
            }
            Pref::HiddenServersFolder(on) => {
                prefs.hidden_servers_folder = Some(on);
                cx.keep("hidden_servers_folder", on);
                cx.request(Request::Changed(Shown::Lists));
            }
            Pref::ShowServer(id) => {
                if crate::rail::keep_listed(&mut prefs.hidden_servers, &id, false) {
                    let hidden = prefs.hidden_servers.clone();
                    cx.keep("hidden_servers", hidden);
                    cx.request(Request::Changed(Shown::Lists));
                }
            }
            Pref::ServerPinner(on) => {
                prefs.server_pinner = Some(on);
                cx.keep("server_pinner", on);
                cx.request(Request::Changed(Shown::Lists));
            }
            Pref::UnpinServer(id) => {
                if crate::rail::keep_listed(&mut prefs.pinned_servers, &id, false) {
                    let pinned = prefs.pinned_servers.clone();
                    cx.keep("pinned_servers", pinned);
                    cx.request(Request::Changed(Shown::Lists));
                }
            }
            Pref::UnreadCountBadge(on) => {
                prefs.unread_count_badge = Some(on);
                apply_av(prefs);
                cx.keep("unread_count_badge", on);
                cx.request(Request::Changed(Shown::Lists));
            }
            Pref::UnreadCountMuted(on) => {
                prefs.unread_count_muted = Some(on);
                cx.keep("unread_count_muted", on);
                cx.request(Request::Changed(Shown::Lists));
            }
            Pref::MessagePeek(on) => {
                prefs.message_peek = Some(on);
                apply_av(prefs);
                cx.keep("message_peek", on);
                cx.request(Request::Changed(Shown::Lists));
            }
            Pref::MuteAllServers(on) => {
                prefs.mute_all_servers = Some(on);
                cx.keep("mute_all_servers", on);
            }
            Pref::NewUserIndicator(on) => {
                prefs.new_user_indicator = Some(on);
                cx.request(Request::Changed(Shown::Rows));
                cx.keep("new_user_indicator", on);
            }
            Pref::BlockKeywords(on) => {
                prefs.block_keywords = Some(on);
                backcord_core::extras::set_block_keywords(
                    on,
                    prefs.blocked_words.as_deref().unwrap_or_default(),
                );
                cx.keep("block_keywords", on);
                cx.dispatch(Action::RefilterHidden);
            }
            Pref::BlockedWords(list) => {
                backcord_core::extras::set_block_keywords(
                    prefs.block_keywords.unwrap_or(false),
                    &list,
                );
                prefs.blocked_words = Some(list.clone());
                cx.keep("blocked_words", list);
                cx.dispatch(Action::RefilterHidden);
            }
            Pref::ServerInfo(on) => {
                prefs.server_info = Some(on);
                cx.keep("server_info", on);
            }
            Pref::EmbeddedUrls(on) => {
                prefs.embedded_urls = Some(on);
                backcord_core::extras::set_embedded_urls(on);
                cx.keep("embedded_urls", on);
            }
            Pref::InstantScreenshare(on) => {
                prefs.instant_screenshare = Some(on);
                cx.keep("instant_screenshare", on);
            }
            Pref::CustomUserColors(on) => {
                prefs.custom_user_colors = Some(on);
                cx.keep("custom_user_colors", on);
                cx.request(Request::Changed(Shown::Rows));
                cx.request(Request::Changed(Shown::Roster));
            }
            Pref::UserColors(text) => {
                prefs.user_colors = Some(text.clone());
                cx.keep("user_colors", text);
                cx.request(Request::Changed(Shown::Rows));
                cx.request(Request::Changed(Shown::Roster));
            }
            Pref::Timezones(on) => {
                prefs.timezones = Some(on);
                cx.keep("timezones", on);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::UserTimezones(text) => {
                prefs.user_timezones = Some(text.clone());
                cx.keep("user_timezones", text);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::StatusPresets(on) => {
                prefs.status_presets_on = Some(on);
                cx.keep("status_presets_on", on);
            }
            Pref::ProfileSets(on) => {
                prefs.profile_sets = Some(on);
                cx.keep("profile_sets", on);
            }
            Pref::Modes(on) => {
                prefs.modes_on = Some(on);
                cx.keep("modes_on", on);
            }
            Pref::FavoriteMedia(on) => {
                prefs.favorite_media = Some(on);
                backcord_core::extras::set_favorite_media(on);
                cx.keep("favorite_media", on);
            }
            Pref::FileHostCustom(field, typed) => {
                let (slot, key) = match field {
                    0 => (&mut prefs.file_host_url, "file_host_url"),
                    1 => (&mut prefs.file_host_token, "file_host_token"),
                    2 => (&mut prefs.file_host_field, "file_host_field"),
                    _ => (&mut prefs.file_host_link, "file_host_link"),
                };
                *slot = Some(typed.clone());
                cx.keep(key, typed);
            }
            Pref::OfficePreview(on) => {
                prefs.office_preview = Some(on);
                backcord_core::extras::set_office_preview(on);
                cx.keep("office_preview", on);
            }
            Pref::FixFileExtensions(on) => {
                prefs.fix_file_extensions = Some(on);
                backcord_core::extras::set_fix_file_extensions(on);
                cx.keep("fix_file_extensions", on);
            }
            Pref::CopyFileContents(on) => {
                prefs.copy_file_contents = Some(on);
                cx.keep("copy_file_contents", on);
            }
            Pref::VoiceDownload(on) => {
                prefs.voice_download = Some(on);
                cx.keep("voice_download", on);
            }
            Pref::ImageFilename(on) => {
                prefs.image_filename = Some(on);
                cx.keep("image_filename", on);
            }
            Pref::NoMosaic(on) => {
                prefs.no_mosaic = Some(on);
                crate::media::set_no_mosaic(on);
                cx.request(Request::Changed(Shown::Rows));
                cx.keep("no_mosaic", on);
            }
            Pref::GifTransfer(on) => {
                prefs.gif_transfer = Some(on);
                cx.keep("gif_transfer", on);
            }
            Pref::HideMedia(on) => {
                prefs.hide_media = Some(on);
                cx.request(Request::Changed(Shown::Rows));
                cx.keep("hide_media", on);
            }
            Pref::StickerBlocker(on) => {
                prefs.sticker_blocker = Some(on);
                cx.request(Request::Changed(Shown::Rows));
                cx.keep("sticker_blocker", on);
            }
            Pref::BlockedStickers(list) => {
                prefs.blocked_stickers = Some(list.clone());
                cx.request(Request::Changed(Shown::Rows));
                cx.keep("blocked_stickers", list);
            }
            Pref::TriggerWarning(on) => {
                prefs.trigger_warning = Some(on);
                cx.keep("trigger_warning", on);
            }
            Pref::TriggerWords(list) => {
                prefs.trigger_words = Some(list.clone());
                cx.keep("trigger_words", list);
            }
            Pref::GifCollections(on) => {
                prefs.gif_collections_on = Some(on);
                cx.keep("gif_collections_on", on);
            }
            Pref::ForceMono(on) => {
                prefs.force_mono = Some(on);
                apply_av(prefs);
                cx.keep("force_mono", on);
            }
            Pref::SoloAudio(on) => {
                prefs.solo_audio = Some(on);
                apply_av(prefs);
                cx.keep("solo_audio", on);
            }
            Pref::SoloPeople(list) => {
                prefs.solo_people = Some(list.clone());
                apply_av(prefs);
                cx.keep("solo_people", list);
            }
            Pref::UniversalVolume(on) => {
                prefs.universal_volume = Some(on);
                apply_av(prefs);
                cx.keep("universal_volume", on);
            }
            Pref::UniversalVolumeLevel(level) => {
                prefs.universal_volume_level = Some(level);
                apply_av(prefs);
                cx.keep("universal_volume_level", level);
            }
            Pref::StereoGuard(on) => {
                prefs.stereo_guard = Some(on);
                apply_av(prefs);
                cx.keep("stereo_guard", on);
            }
            Pref::IgnoreCalls(on) => {
                prefs.ignore_calls = Some(on);
                apply_av(prefs);
                cx.keep("ignore_calls", on);
            }
            Pref::IgnoredCallers(list) => {
                prefs.ignored_callers = Some(list.clone());
                apply_av(prefs);
                cx.keep("ignored_callers", list);
            }
            Pref::CameraSounds(on) => {
                prefs.camera_sounds = Some(on);
                apply_av(prefs);
                cx.keep("camera_sounds", on);
            }
            Pref::FakeMuteDetector(on) => {
                prefs.fake_mute_detector = Some(on);
                cx.keep("fake_mute_detector", on);
            }
            Pref::DisableCameras(on) => {
                prefs.disable_cameras = Some(on);
                cx.keep("disable_cameras", on);
                // The open call's cameras go, or come back, at once.
                cx.touch();
            }
            Pref::VoiceDoubleClick(on) => {
                prefs.voice_double_click = Some(on);
                cx.keep("voice_double_click", on);
            }
            Pref::FullAvatarTiles(on) => {
                prefs.full_avatar_tiles = Some(on);
                cx.keep("full_avatar_tiles", on);
            }
            Pref::ClickToUnmute(on) => {
                prefs.click_to_unmute = Some(on);
                cx.keep("click_to_unmute", on);
            }
            Pref::RandomVoice(on) => {
                prefs.random_voice = Some(on);
                cx.keep("random_voice", on);
            }
            Pref::MicTestButton(on) => {
                prefs.mic_test_button = Some(on);
                cx.keep("mic_test_button", on);
            }
            Pref::RecordMic(on) => {
                prefs.record_mic = Some(on);
                cx.keep("record_mic", on);
            }
            Pref::BiggerStreamPreview(on) => {
                prefs.bigger_stream_preview = Some(on);
                cx.keep("bigger_stream_preview", on);
            }
            Pref::VoiceButtons(on) => {
                prefs.voice_buttons = Some(on);
                cx.keep("voice_buttons", on);
            }
            Pref::UiTweak(tweak, on) => {
                prefs.tweaks.insert(tweak.key().to_owned(), on);
                tweak.set(on);
                let kept = prefs.tweaks.clone();
                cx.keep("tweaks", kept);
                cx.request(Request::Changed(Shown::Rows));
                // All Events' row is the DM list's.
                if tweak == backcord_core::tweaks::Tweak::AllEvents {
                    cx.request(Request::Changed(Shown::Lists));
                }
            }
            Pref::UiTweakText(tweak, typed) => {
                tweak.set_text(&typed);
                prefs.tweak_texts.insert(tweak.key().to_owned(), typed);
                let kept = prefs.tweak_texts.clone();
                cx.keep("tweak_texts", kept);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::OpenInApp(on) => {
                prefs.open_in_app = Some(on);
                backcord_core::extras::set_open_in_app(on);
                cx.keep("open_in_app", on);
            }
            Pref::BlurNsfw(on) => {
                prefs.blur_nsfw = Some(on);
                cx.request(Request::Changed(Shown::Rows));
                cx.keep("blur_nsfw", on);
            }
            Pref::FastPfp(on) => {
                prefs.fast_pfp = Some(on);
                backcord_core::extras::set_fast_pfp(on);
                cx.keep("fast_pfp", on);
            }
            Pref::ClientBlock(on) => {
                prefs.client_block = Some(on);
                backcord_core::extras::set_hidden_people(
                    on,
                    prefs.client_blocked.as_deref().unwrap_or_default(),
                );
                cx.keep("client_block", on);
                cx.dispatch(Action::RefilterHidden);
                cx.request(Request::Changed(Shown::Roster));
            }
            Pref::ClientBlocked(list) => {
                backcord_core::extras::set_hidden_people(
                    prefs.client_block.unwrap_or(false),
                    &list,
                );
                prefs.client_blocked = Some(list.clone());
                cx.keep("client_blocked", list);
                cx.dispatch(Action::RefilterHidden);
                cx.request(Request::Changed(Shown::Roster));
            }
            Pref::FloatingNotes(on) => {
                prefs.floating_notes = Some(on);
                cx.keep("floating_notes", on);
            }
            Pref::FunCommands(on) => {
                prefs.fun_commands = Some(on);
                cx.keep("fun_commands", on);
            }
            Pref::SentFromMyUname(on) => {
                prefs.sent_from = Some(on);
                cx.keep("sent_from", on);
            }
            Pref::KeyboardSounds(on) => {
                prefs.keyboard_sounds = Some(on);
                cx.keep("keyboard_sounds", on);
            }
            Pref::KeyboardSwitch(index) => {
                let index = backcord_core::fun_sounds::Switch::from_index(index).index();
                prefs.keyboard_switch = Some(index);
                cx.keep("keyboard_switch", index);
                crate::fun::try_switch(cx);
            }
            Pref::KeyboardVolume(percent, done) => {
                let percent = percent.min(200) as u8;
                prefs.keyboard_volume = Some(percent);
                if done {
                    cx.keep("keyboard_volume", percent);
                    crate::fun::try_switch(cx);
                }
            }
            Pref::Moyai(on) => {
                prefs.moyai = Some(on);
                cx.keep("moyai", on);
            }
            Pref::SoundTriggers(on) => {
                prefs.sound_triggers = Some(on);
                cx.keep("sound_triggers", on);
            }
            Pref::Animalese(on) => {
                prefs.animalese = Some(on);
                cx.keep("animalese", on);
            }
            Pref::Husk(on) => {
                prefs.husk = Some(on);
                cx.keep("husk", on);
            }
            Pref::Snowfall(on) => {
                prefs.snowfall = Some(on);
                cx.keep("snowfall", on);
            }
            Pref::CursorBuddy(on) => {
                prefs.cursor_buddy = Some(on);
                cx.keep("cursor_buddy", on);
            }
            Pref::Ghosted(on) => {
                prefs.ghosted = Some(on);
                apply_av(prefs);
                cx.request(Request::Changed(Shown::Lists));
                cx.keep("ghosted", on);
            }
            Pref::SoundTriggerWords(words) => {
                prefs.sound_trigger_words = Some(words.clone());
                cx.keep("sound_trigger_words", words);
            }
            Pref::HuskEmoji(emoji) => {
                prefs.husk_emoji = Some(emoji.clone());
                cx.keep("husk_emoji", emoji);
            }
            Pref::PunishmentCommands(on) => {
                prefs.punishment_commands = Some(on);
                cx.keep("punishment_commands", on);
            }
            Pref::BetterBanReasons(on) => {
                prefs.better_ban_reasons = Some(on);
                cx.keep("better_ban_reasons", on);
            }
            Pref::FastDeleteChannels(on) => {
                prefs.fast_delete_channels = Some(on);
                cx.keep("fast_delete_channels", on);
            }
            Pref::VoiceChatUtilities(on) => {
                prefs.voice_chat_utilities = Some(on);
                cx.keep("voice_chat_utilities", on);
            }
            Pref::StaffScanner(on) => {
                prefs.staff_scanner = Some(on);
                cx.request(Request::Changed(Shown::Lists));
                cx.keep("staff_scanner", on);
            }
            Pref::PunishPrefix(prefix) => {
                prefs.punish_prefix = Some(prefix.clone());
                cx.keep("punish_prefix", prefix);
            }
            Pref::BanReasons(reasons) => {
                prefs.ban_reasons = Some(reasons.clone());
                cx.keep("ban_reasons", reasons);
            }
            Pref::AutoTranslate(on) => {
                prefs.auto_translate = Some(on);
                cx.keep("auto_translate", on);
            }
            Pref::AutoTranslatePeople(list) => {
                prefs.auto_translate_people = Some(list.clone());
                cx.keep("auto_translate_people", list);
            }
            Pref::Tc(switch, on) => {
                *switch.slot(prefs) = Some(on);
                switch.apply(prefs);
                cx.keep(switch.key(), on);
                if switch.relays() {
                    cx.request(Request::Changed(Shown::Rows));
                }
                if switch == TcSwitch::HideMessages && !on {
                    backcord_core::extras::unhide_items();
                    cx.dispatch(Action::RefilterHidden);
                }
            }
            Pref::QuickReactions(list) => {
                prefs.quick_reactions = Some(list.clone());
                cx.keep("quick_reactions", list);
            }
            // A list changed: kept, handed to the core as its switch
            // does, and the messages shown drawn again with it.
            Pref::ContentWarned(list) => {
                prefs.content_warned = Some(list.clone());
                TcSwitch::ContentWarning.apply(prefs);
                cx.keep("content_warned", list);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::EmojiWhitelist(list) => {
                prefs.emoji_whitelist = Some(list.clone());
                TcSwitch::WhitelistedEmojis.apply(prefs);
                cx.keep("emoji_whitelist", list);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::UrlPatterns(list) => {
                prefs.url_patterns = Some(list.clone());
                TcSwitch::UrlHighlighter.apply(prefs);
                cx.keep("url_patterns", list);
                cx.request(Request::Changed(Shown::Rows));
            }
            Pref::ChannelGallery(on) => {
                prefs.channel_gallery = Some(on);
                cx.keep("channel_gallery", on);
            }
            Pref::MediaWall(on) => {
                prefs.media_wall = Some(on);
                cx.keep("media_wall", on);
            }
            Pref::MissedPanel(on) => {
                prefs.missed_panel = Some(on);
                cx.keep("missed_panel", on);
            }
            Pref::UserVoiceShow(on) => {
                prefs.user_voice_show = Some(on);
                cx.keep("user_voice_show", on);
                cx.request(Request::Changed(Shown::Lists));
            }
            Pref::StatusCycler(on) => {
                prefs.status_cycler = Some(on);
                cx.keep("status_cycler", on);
            }
            Pref::StatusCyclerMinutes(minutes) => {
                prefs.status_cycler_minutes = Some(minutes.max(1));
                cx.keep("status_cycler_minutes", minutes.max(1));
            }
            Pref::StatusCyclerRemove(index) => {
                let statuses = prefs.status_cycler_statuses.get_or_insert_with(Vec::new);
                if index < statuses.len() {
                    statuses.remove(index);
                }
                let statuses = statuses.clone();
                cx.keep("status_cycler_statuses", statuses);
            }
            Pref::SoundPad(on) => {
                prefs.soundpad = Some(on);
                if !on {
                    backcord_core::backcord_discord::soundpad::stop();
                }
                cx.keep("soundpad", on);
            }
            Pref::SoundPadAdd(paths) => {
                let sounds = prefs.soundpad_sounds.get_or_insert_with(Vec::new);
                for path in paths {
                    let path = path.to_string_lossy().into_owned();
                    if !sounds.contains(&path) && sounds.len() < 24 {
                        sounds.push(path);
                    }
                }
                let sounds = sounds.clone();
                cx.keep("soundpad_sounds", sounds);
            }
            Pref::SoundPadRemove(index) => {
                let sounds = prefs.soundpad_sounds.get_or_insert_with(Vec::new);
                if index < sounds.len() {
                    sounds.remove(index);
                }
                let sounds = sounds.clone();
                cx.keep("soundpad_sounds", sounds);
            }
            Pref::AntiGroupCall(on) => {
                prefs.anti_group_call = Some(on);
                cx.dispatch(backcord_core::application::Action::AntiGroupCall(on));
                cx.keep("anti_group_call", on);
            }
            Pref::AutoDelete(on) => {
                prefs.auto_delete = Some(on);
                let now = backcord_core::clock::now_ms();
                prefs.auto_delete_since = Some(now);
                crate::settings::auto_delete(prefs);
                cx.keep("auto_delete_since", now);
                cx.keep("auto_delete", on);
            }
            Pref::AutoDeleteAfter(index) => {
                prefs.auto_delete_after = Some(index);
                crate::settings::auto_delete(prefs);
                cx.keep("auto_delete_after", index);
            }
            Pref::AutoBump(on) => {
                prefs.auto_bump = Some(on);
                // It's this account's from now on, whichever had it.
                if on {
                    prefs
                        .auto_bump_user
                        .clone_from(&cx.client.state().discord_user);
                }
                crate::settings::auto_bump(prefs);
                let user = prefs.auto_bump_user.clone();
                cx.keep("auto_bump_user", user);
                cx.keep("auto_bump", on);
            }
            Pref::AutoBumpChannel(text) => {
                prefs.auto_bump_channel = Some(text.clone());
                prefs
                    .auto_bump_user
                    .clone_from(&cx.client.state().discord_user);
                crate::settings::auto_bump(prefs);
                let user = prefs.auto_bump_user.clone();
                cx.keep("auto_bump_user", user);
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
                // Sent once the typing rests (`Typing::CustomActivity`).
                extras::write_activity(data, field, text);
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
            Pref::MusicPresence(on) => {
                prefs.music_presence = Some(on);
                music_presence(prefs);
                cx.keep("music_presence", on);
            }
            Pref::MusicPresenceService(_)
            | Pref::MusicPresenceText(..)
            | Pref::MusicPresenceSpotifyFirst(_) => {
                // Its name and key go out once the typing rests.
                let typing = matches!(pref, Pref::MusicPresenceText(..));
                let data = prefs
                    .music_presence_data
                    .get_or_insert_with(Default::default);
                match pref {
                    Pref::MusicPresenceService(service) => data.service = service,
                    Pref::MusicPresenceText(0, text) => data.username = text,
                    Pref::MusicPresenceText(_, text) => data.api_key = text,
                    Pref::MusicPresenceSpotifyFirst(on) => data.spotify_first = on,
                    _ => {}
                }
                if !typing {
                    music_presence(prefs);
                }
                let kept = prefs.music_presence_data.clone();
                cx.keep("music_presence_data", kept);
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
                cx.keep("auto_voice_status_text", text);
            }
            Pref::AutoVoiceStatusPlain(text) => {
                prefs.auto_voice_status_plain = Some(text.clone());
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
            Pref::Questify(on) => {
                prefs.questify = Some(on);
                cx.keep("questify", on);
                crate::questify::apply(cx.client, &cx.layout.prefs);
            }
            Pref::QuestifySet(change) => questify::apply(cx, change),
            Pref::BadgeFarmer(on) => {
                prefs.badge_farmer = Some(on);
                cx.keep("badge_farmer", on);
                cx.client
                    .dispatch(backcord_core::application::Action::BadgeFarm(
                        backcord_core::application::FarmInput::Enable(on),
                    ));
            }
            Pref::BadgeFarm(input) => {
                cx.client
                    .dispatch(backcord_core::application::Action::BadgeFarm(input));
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
            Pref::SpoofedHouse(index, on)
            | Pref::SpoofedNitro(index, on)
            | Pref::SpoofedBoost(index, on) => {
                use backcord_core::badge_spoofer::BadgeSpoofer;
                let now = prefs.badge_spoofer();
                let (mask, chosen, key) = match pref {
                    Pref::SpoofedHouse(..) => (
                        now.house,
                        &mut prefs.badge_spoofer_houses,
                        "badge_spoofer_houses",
                    ),
                    Pref::SpoofedNitro(..) => (
                        now.nitro,
                        &mut prefs.badge_spoofer_nitros,
                        "badge_spoofer_nitros",
                    ),
                    _ => (
                        now.boost,
                        &mut prefs.badge_spoofer_boosts,
                        "badge_spoofer_boosts",
                    ),
                };
                let mask = u32::from(BadgeSpoofer::toggled(mask, index, on));
                *chosen = Some(mask);
                let settings = prefs.badge_spoofer();
                cx.dispatch(Action::SpoofBadges(settings));
                cx.keep(key, mask);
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
            Pref::SysplusKeepAwake(on) => {
                prefs.sysplus_keep_awake = Some(on);
                cx.keep("sysplus_keep_awake", on);
            }
            Pref::SysplusAwakeDisplay(on) => {
                prefs.sysplus_awake_display = Some(on);
                cx.keep("sysplus_awake_display", on);
            }
        }
        cx.touch();
    }
}

/// A preset's name, at its longest.
pub(super) const PRESET_NAME: usize = 40;

/// What follows Make Portable: a restart at once. Until it, another start
/// took the new folder, where nothing ran yet, and two BACKCORDs were on
/// one login.
fn once_portable<T, E>(made: &Result<T, E>) -> Option<Request> {
    made.is_ok().then_some(Request::Restart)
}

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
    index
}

/// How long a sound's file that nothing chooses is left alone: it may be
/// one just written, of an import or a save still going on.
const SETTLING: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Whether the sound's file called `name`, after when it was written
/// ([`stamp`]), is under [`SETTLING`] old at `now`.
fn settling(name: &str, now: u128) -> bool {
    let stamp = name.strip_prefix(CHOSEN).unwrap_or(name);
    let end = stamp
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(stamp.len());
    stamp[..end]
        .parse::<u128>()
        .is_ok_and(|stamp| now.abs_diff(stamp) < SETTLING.as_nanos())
}

/// Keeps the presets and the one playing, and deletes the files no preset,
/// nor Place Sounds, chooses any more: those this change `let_go` at once,
/// the others once they aren't new ([`settling`]).
fn keep_presets(cx: &Cx<'_>, let_go: &[String]) {
    let voice = &cx.layout.voice;
    cx.keep("sound_presets", &voice.sound_presets);
    cx.keep("sound_preset", voice.sound_preset);
    let folder = cx.client.root().join(backcord_core::sounds::FOLDER);
    let Ok(files) = std::fs::read_dir(&folder) else {
        return;
    };
    // Place Sounds' copies are in the same folder, under the same names; a
    // word's file isn't known while the words are sealed.
    if crate::sound_extras::words_locked(&cx.layout.prefs) {
        return;
    }
    let mut places = crate::sound_extras::place_sounds(&cx.layout.prefs);
    places.extend(crate::sound_extras::word_sounds(&cx.layout.prefs));
    let now = stamp();
    for file in files.flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        let chosen = voice
            .sound_presets
            .iter()
            .any(|preset| preset.files.values().any(|kept| kept.file == name))
            || places.iter().any(|(_, kept, _)| **kept == *name);
        if name.starts_with(CHOSEN)
            && !chosen
            && (let_go.iter().any(|gone| *gone == name) || !settling(&name, now))
            && let Err(error) = std::fs::remove_file(file.path())
        {
            tracing::warn!(%error, "could not delete a sound nothing chooses");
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
    let file = keep_sound(root, &data, &extension)?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.clone());
    Ok(crate::layout::ChosenSound {
        file,
        name,
        made: None,
    })
}

/// What the names of the sounds kept now tell them apart by.
fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

/// Writes a chosen or made sound's `data` in the data folder `root`'s
/// sounds: its file's name there.
fn keep_sound(root: &std::path::Path, data: &[u8], extension: &str) -> Result<String, String> {
    let file = format!("{CHOSEN}{}.{extension}", stamp());
    let folder = root.join(backcord_core::sounds::FOLDER);
    std::fs::create_dir_all(&folder)
        .and_then(|()| crate::small_tools::write_whole(&folder.join(&file), data))
        .map_err(|error| error.to_string())?;
    Ok(file)
}

/// The preset `into`, its place and name, if it's still there.
fn still_there(into: Option<(usize, String)>, cx: &Cx<'_>) -> Option<usize> {
    let presets = &cx.layout.voice.sound_presets;
    into.filter(|(at, name)| presets.get(*at).is_some_and(|preset| preset.name == *name))
        .map(|(at, _)| at)
}

impl Settings {
    /// A file chosen for the sound at `index` in `Sound::ALL`, copied in:
    /// it goes in the preset `into` (its place and name) that played as the
    /// file was asked for, or in a new one in place of Discord's.
    pub(in crate::settings) fn sound_picked(
        &mut self,
        index: usize,
        into: Option<(usize, String)>,
        picked: Result<crate::layout::ChosenSound, String>,
        cx: &mut Cx<'_>,
    ) {
        let into = still_there(into, cx);
        self.sound_into(index, into, picked, cx);
    }

    /// A sound made for the one at `index`, saved while the preset `into`
    /// (its place and name) played, or Discord's: it goes in that preset if
    /// it's still there, else in a new one.
    pub(in crate::settings) fn sound_made(
        &mut self,
        index: usize,
        into: Option<(usize, String)>,
        made: Result<crate::layout::ChosenSound, String>,
        cx: &mut Cx<'_>,
    ) {
        self.maker_saved(index, made.is_ok());
        let into = still_there(into, cx);
        self.sound_into(index, into, made, cx);
    }

    /// `picked` put in the preset at `into`, or in a new one, for the sound
    /// at `index`; it plays, if that preset does.
    fn sound_into(
        &mut self,
        index: usize,
        into: Option<usize>,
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
                let preset = into
                    .filter(|preset| *preset < cx.layout.voice.sound_presets.len())
                    .unwrap_or_else(|| new_preset(cx));
                let let_go = cx.layout.voice.sound_presets[preset]
                    .files
                    .insert(sound, chosen)
                    .map(|kept| kept.file);
                keep_presets(cx, let_go.as_slice());
                if cx.layout.voice.sound_preset == Some(preset) {
                    try_sound(cx, sound);
                }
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

/// Testcord 68-124's plugins for messages in chat that are only a switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcSwitch {
    NoEdited,
    PinIcon,
    WordCount,
    ReplyTimestamp,
    ToneIndicators,
    MagnetCards,
    SongLink,
    SortReactions,
    QuickReactions,
    AllMessageButtons,
    QuickMention,
    ExportMessage,
    FindReply,
    HideMessages,
    LastActive,
    ContentWarning,
    UrlHighlighter,
    Unindent,
    MoreJumbo,
    MessageColors,
    FloorRelative,
    ImageLink,
    WhitelistedEmojis,
    SilentEdit,
}

impl TcSwitch {
    /// Every one, in the order Plugins lists them.
    pub const ALL: [TcSwitch; 24] = [
        TcSwitch::NoEdited,
        TcSwitch::PinIcon,
        TcSwitch::WordCount,
        TcSwitch::ReplyTimestamp,
        TcSwitch::ToneIndicators,
        TcSwitch::MagnetCards,
        TcSwitch::SongLink,
        TcSwitch::SortReactions,
        TcSwitch::QuickReactions,
        TcSwitch::AllMessageButtons,
        TcSwitch::QuickMention,
        TcSwitch::ExportMessage,
        TcSwitch::FindReply,
        TcSwitch::HideMessages,
        TcSwitch::LastActive,
        TcSwitch::ContentWarning,
        TcSwitch::UrlHighlighter,
        TcSwitch::Unindent,
        TcSwitch::MoreJumbo,
        TcSwitch::MessageColors,
        TcSwitch::FloorRelative,
        TcSwitch::ImageLink,
        TcSwitch::WhitelistedEmojis,
        TcSwitch::SilentEdit,
    ];

    /// Its place in the preferences.
    pub fn slot(self, prefs: &mut crate::layout::Prefs) -> &mut Option<bool> {
        match self {
            TcSwitch::NoEdited => &mut prefs.no_edited,
            TcSwitch::PinIcon => &mut prefs.pin_icon,
            TcSwitch::WordCount => &mut prefs.word_count,
            TcSwitch::ReplyTimestamp => &mut prefs.reply_timestamp,
            TcSwitch::ToneIndicators => &mut prefs.tone_indicators,
            TcSwitch::MagnetCards => &mut prefs.magnet_cards,
            TcSwitch::SongLink => &mut prefs.song_link,
            TcSwitch::SortReactions => &mut prefs.sort_reactions,
            TcSwitch::QuickReactions => &mut prefs.quick_reactions_on,
            TcSwitch::AllMessageButtons => &mut prefs.all_message_buttons,
            TcSwitch::QuickMention => &mut prefs.quick_mention,
            TcSwitch::ExportMessage => &mut prefs.export_message,
            TcSwitch::FindReply => &mut prefs.find_reply,
            TcSwitch::HideMessages => &mut prefs.hide_messages,
            TcSwitch::LastActive => &mut prefs.last_active,
            TcSwitch::ContentWarning => &mut prefs.content_warning,
            TcSwitch::UrlHighlighter => &mut prefs.url_highlighter,
            TcSwitch::Unindent => &mut prefs.unindent,
            TcSwitch::MoreJumbo => &mut prefs.more_jumbo,
            TcSwitch::MessageColors => &mut prefs.message_colors,
            TcSwitch::FloorRelative => &mut prefs.floor_relative,
            TcSwitch::ImageLink => &mut prefs.image_link,
            TcSwitch::WhitelistedEmojis => &mut prefs.emoji_whitelist_on,
            TcSwitch::SilentEdit => &mut prefs.silent_edit,
        }
    }

    /// Whether it's on in `prefs`; each starts off.
    pub fn on(self, prefs: &crate::layout::Prefs) -> bool {
        match self {
            TcSwitch::NoEdited => prefs.no_edited,
            TcSwitch::PinIcon => prefs.pin_icon,
            TcSwitch::WordCount => prefs.word_count,
            TcSwitch::ReplyTimestamp => prefs.reply_timestamp,
            TcSwitch::ToneIndicators => prefs.tone_indicators,
            TcSwitch::MagnetCards => prefs.magnet_cards,
            TcSwitch::SongLink => prefs.song_link,
            TcSwitch::SortReactions => prefs.sort_reactions,
            TcSwitch::QuickReactions => prefs.quick_reactions_on,
            TcSwitch::AllMessageButtons => prefs.all_message_buttons,
            TcSwitch::QuickMention => prefs.quick_mention,
            TcSwitch::ExportMessage => prefs.export_message,
            TcSwitch::FindReply => prefs.find_reply,
            TcSwitch::HideMessages => prefs.hide_messages,
            TcSwitch::LastActive => prefs.last_active,
            TcSwitch::ContentWarning => prefs.content_warning,
            TcSwitch::UrlHighlighter => prefs.url_highlighter,
            TcSwitch::Unindent => prefs.unindent,
            TcSwitch::MoreJumbo => prefs.more_jumbo,
            TcSwitch::MessageColors => prefs.message_colors,
            TcSwitch::FloorRelative => prefs.floor_relative,
            TcSwitch::ImageLink => prefs.image_link,
            TcSwitch::WhitelistedEmojis => prefs.emoji_whitelist_on,
            TcSwitch::SilentEdit => prefs.silent_edit,
        }
        // Find Reply is on until turned off, as a plain menu row, and
        // Reply Timestamp and Unindent, which only show messages better.
        .unwrap_or(matches!(
            self,
            TcSwitch::FindReply | TcSwitch::ReplyTimestamp | TcSwitch::Unindent
        ))
    }

    /// The name its preference is kept under.
    pub fn key(self) -> &'static str {
        match self {
            TcSwitch::NoEdited => "no_edited",
            TcSwitch::PinIcon => "pin_icon",
            TcSwitch::WordCount => "word_count",
            TcSwitch::ReplyTimestamp => "reply_timestamp",
            TcSwitch::ToneIndicators => "tone_indicators",
            TcSwitch::MagnetCards => "magnet_cards",
            TcSwitch::SongLink => "song_link",
            TcSwitch::SortReactions => "sort_reactions",
            TcSwitch::QuickReactions => "quick_reactions_on",
            TcSwitch::AllMessageButtons => "all_message_buttons",
            TcSwitch::QuickMention => "quick_mention",
            TcSwitch::ExportMessage => "export_message",
            TcSwitch::FindReply => "find_reply",
            TcSwitch::HideMessages => "hide_messages",
            TcSwitch::LastActive => "last_active",
            TcSwitch::ContentWarning => "content_warning",
            TcSwitch::UrlHighlighter => "url_highlighter",
            TcSwitch::Unindent => "unindent",
            TcSwitch::MoreJumbo => "more_jumbo",
            TcSwitch::MessageColors => "message_colors",
            TcSwitch::FloorRelative => "floor_relative",
            TcSwitch::ImageLink => "image_link",
            TcSwitch::WhitelistedEmojis => "emoji_whitelist_on",
            TcSwitch::SilentEdit => "silent_edit",
        }
    }

    /// Whether the messages' text is laid out again as it turns.
    pub fn relays(self) -> bool {
        matches!(
            self,
            TcSwitch::NoEdited
                | TcSwitch::PinIcon
                | TcSwitch::WordCount
                | TcSwitch::ReplyTimestamp
                | TcSwitch::ToneIndicators
                | TcSwitch::MagnetCards
                | TcSwitch::SongLink
                | TcSwitch::SortReactions
                | TcSwitch::ContentWarning
                | TcSwitch::UrlHighlighter
                | TcSwitch::Unindent
                | TcSwitch::MoreJumbo
                | TcSwitch::MessageColors
                | TcSwitch::FloorRelative
                | TcSwitch::WhitelistedEmojis
        )
    }

    /// The core's part of those it acts in, as `prefs` say now.
    pub fn apply(self, prefs: &crate::layout::Prefs) {
        let on = self.on(prefs);
        match self {
            TcSwitch::ContentWarning => backcord_core::extras::set_content_warning(
                on,
                prefs.content_warned.as_deref().unwrap_or_default(),
            ),
            TcSwitch::UrlHighlighter => backcord_core::extras::set_url_patterns(
                on,
                prefs.url_patterns.as_deref().unwrap_or_default(),
            ),
            TcSwitch::Unindent => backcord_core::extras::set_unindent(on),
            TcSwitch::MoreJumbo => backcord_core::extras::set_more_jumbo(on),
            TcSwitch::MessageColors => backcord_core::extras::set_message_colors(on),
            TcSwitch::FloorRelative => backcord_core::extras::set_floor_relative(on),
            TcSwitch::ImageLink => backcord_core::extras::set_keep_image_links(on),
            TcSwitch::WhitelistedEmojis => backcord_core::extras::set_emoji_whitelist(
                on,
                prefs.emoji_whitelist.as_deref().unwrap_or_default(),
            ),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, once_portable};

    #[test]
    fn a_portable_backcord_restarts_before_another_can_start() {
        assert!(matches!(
            once_portable(&Ok::<(), ()>(())),
            Some(Request::Restart)
        ));
        assert!(once_portable(&Err::<(), ()>(())).is_none(), "nothing made");
    }
}
