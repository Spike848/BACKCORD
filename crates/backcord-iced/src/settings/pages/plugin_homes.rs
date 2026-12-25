//! Where plugin cards show besides Plugins' search: those about another
//! page's subject are on that page, under its own Plugins heading (Themes,
//! Messages, Voice & Video, Notifications, Content & Social, Security and
//! Advanced), and the tools on Tools.
//! Plugins keeps the rest, and its search still finds every card. Each card
//! is known by its switch's preference without what it sets
//! (`sysplus_safe::key`), the same in every language.

use std::{collections::HashMap, sync::LazyLock};

use super::Pref;
use crate::settings::Section;

const APPEARANCE: &[&str] = &[
    // Custom Folder Icons
    "Look(On(CustomFolderIcons, ))",
    // Plain Folder Icon
    "UiTweak(PlainFolderIcon, )",
    // Font Loader
    "Look(On(FontLoader, ))",
    // Living Accent
    "Look(On(LivingAccent, ))",
    // Smooth Messages
    "Look(On(SmoothMessages, ))",
    // Typing Settings
    "Look(On(TypingSettings, ))",
    // Panel Layout
    "Look(On(PanelLayout, ))",
    // Collapsible UI
    "CollapsibleUi()",
    // Hide Chat Buttons
    "UiTweak(HideChatButtons, )",
    // IRC Colors
    "UiTweak(IrcColors, )",
    // macOS Buttons
    "UiTweak(MacButtons, )",
    // Window Title
    "UiTweak(WindowTitle, )",
    // Loading Quotes
    "UiTweak(LoadingQuotes, )",
    // Quick Theme Switcher
    "UiTweak(ThemeSwitcher, )",
    // Auto Theme Switcher
    "Tweak(On(AutoTheme, ))",
    // No Nitro Upsell
    "UiTweak(NoNitroUpsell, )",
    // Chat Bubbles
    "Mp3(On(ChatBubbles, ))",
    // High Contrast Focus
    "Mq10(On(FocusRing, ))",
    // Nitro Client Themes
    "Mq10(On(NitroThemes, ))",
    // No Minimum Window Size
    "Mp3(On(SmallWindow, ))",
    // Settings Theme
    "Mq10(On(SettingsTheme, ))",
    // Wallpaper Colours
    "Mq10(On(WallpaperColours, ))",
    // Window Material
    "Mq10(On(WindowMaterial, ))",
    // Zoom per Account
    "Mp3(On(AccountZoom, ))",
    // Animated Background
    "Mr3(On(Background, ))",
    // Messenger Skin
    "Mr3(On(Messenger, ))",
    // Retro Discord
    "Mr3(On(Retro, ))",
    // Server Labels
    "Mp3(On(ServerLabels, ))",
    // Clean Channel Names
    "Tweak(On(CleanChannelNames, ))",
    // Channel Badges
    "Tweak(On(ChannelBadges, ))",
    // No Role Headers
    "Tweak(On(NoRoleHeaders, ))",
    // Member Count
    "Tweak(On(MemberCount, ))",
    // Unread Count Badge
    "UnreadCountBadge()",
    // Message Peek
    "MessagePeek()",
    // Platform Indicators
    "PlatformIndicators()",
];

const VOICE: &[&str] = &[
    // Call Sleep Timer
    "Mp4(On(SleepTimer, ))",
    // Camera Image
    "Mq7(On(CameraImage, ))",
    // Controller Navigation
    "Mq10(On(Controller, ))",
    // Input Mode per Channel
    "Mp4(On(InputModePerChannel, ))",
    // Keep Awake in Calls
    "SysplusKeepAwake()",
    // Soundboard Log
    "Mq6(On(SoundboardLog, ))",
    // Stream Deck
    "Mq4(On(StreamDeck, ))",
    // Taskbar Call Buttons
    "Mq7(On(Thumbar, ))",
    // Voice Priority Ducking
    "Mq6(On(PriorityDucking, ))",
    // Voice State Export
    "Mp6(On(VoiceExport, ))",
    // Call Timer
    "CallTimer()",
    // Voice Channel Search
    "VoiceChannelSearch()",
    // Friends in Voice
    "FriendsInVoice()",
    // VC Panel Settings
    "VcPanelSettings()",
    // Instant Screenshare
    "InstantScreenshare()",
    // Force Mono
    "ForceMono()",
    // Solo Audio
    "SoloAudio()",
    // Universal Volume
    "UniversalVolume()",
    // Stereo Guard
    "StereoGuard()",
    // Ignore Calls
    "IgnoreCalls()",
    // Camera Sounds
    "CameraSounds()",
    // Fake Mute Detector
    "FakeMuteDetector()",
    // Disable Cameras
    "DisableCameras()",
    // Voice Double Click
    "VoiceDoubleClick()",
    // Full Avatar Tiles
    "FullAvatarTiles()",
    // Click to Unmute
    "ClickToUnmute()",
    // Voice Buttons
    "VoiceButtons()",
    // Random Voice
    "RandomVoice()",
    // Mic Test Button
    "MicTestButton()",
    // Record My Mic
    "RecordMic()",
    // Bigger Stream Preview
    "BiggerStreamPreview()",
    // Network Diagnostic
    "Mq6(On(NetworkDiagnostic, ))",
    // Stream Crop
    "Mq7(On(StreamCrop, ))",
    // Unmirrored Camera
    "Mp4(On(UnmirroredCamera, ))",
    // Double Call
    "Mr1(On(DoubleCall, ))",
    // Microphone VST Plugins
    "Mr1(On(MicVst, ))",
    // Quiet Call
    "Mr1(On(QuietCall, ))",
    // Voice Relay
    "Mr1(On(VoiceRelay, ))",
    // Hide My Eyes
    "Mr2(On(HideEyes, ))",
    // Share to a Browser
    "Mr2(On(BrowserShare, ))",
    // Follow Me
    "Risky(On(FollowMe, ))",
    // Anchor
    "Risky(On(Anchor, ))",
    // Auto Claim
    "Risky(On(AutoClaim, ))",
    // Recent Ban
    "Risky(On(RecentBan, ))",
    // Share Ban Permission
    "Risky(On(ShareBan, ))",
    // Silent Calls
    "SilentCalls()",
    // Anti Group Call
    "AntiGroupCall()",
    // Rejoin Voice
    "RejoinVoice()",
];

const NOTIFICATIONS: &[&str] = &[
    // One Ping per DM
    "NotifyPlugin(OnePing())",
    // Message Notifier
    "NotifyPlugin(MessageNotifier())",
    // Silence Users
    "NotifyPlugin(SilenceUsers())",
    // Bypass Do Not Disturb
    "NotifyPlugin(BypassDnd())",
    // Quiet Hours
    "NotifyPlugin(QuietHours())",
    // Keyword Notify
    "NotifyPlugin(KeywordNotify())",
    // Anti Ping
    "NotifyPlugin(AntiPing())",
    // Voice Alerts
    "Tweak(On(VoiceAlerts, ))",
    // Anti Mod
    "Tweak(On(AntiMod, ))",
    // Typing Alerts
    "Tweak(On(TypingAlerts, ))",
    // No DM While Streaming
    "Tweak(On(NoDmWhileStreaming, ))",
    // XSOverlay
    "Tweak(On(XsOverlay, ))",
    // Muted Badges
    "Mp3(On(MutedBadges, ))",
    // Place Sounds
    "Mq7(On(PlaceSounds, ))",
    // Status Alerts
    "LocalEdit(StatusOn())",
    // No Pending Count
    "Tweak(On(NoPendingCount, ))",
];

const SECURITY: &[&str] = &[
    // Password Protect
    "Look(On(PasswordProtect, ))",
    // Invisible Chat
    "Look(On(InvisibleChat, ))",
    // Login With QR
    "Look(On(LoginWithQr, ))",
    // Metadata Scanner
    "Look(On(MetadataScanner, ))",
    // timeAlog
    "ServerPlugins(Setting(TimeALog, ))",
    // Client Side Block
    "ClientBlock()",
    // Impersonation Alert
    "Mp5(On(Lookalike, ))",
    // Mass Mention Shield
    "Mp5(On(MentionShield, ))",
    // Authenticator
    "Mq11(On(Authenticator, ))",
    // Hide Personal Info
    "Mp5(On(PrivateInfo, ))",
    // Startup Integrity Check
    "Mq11(On(Integrity, ))",
    // VLESS Tunnel
    "Mq11(On(VlessTunnel, ))",
    // Secret Guard
    "Sendguard(Flip(SecretGuard, ))",
];

const MESSAGES: &[&str] = &[
    // Custom Timestamps
    "UiTweak(CustomTimestamps, )",
    // Don't Round My Timestamps
    "Tc(FloorRelative, )",
    // No Edited Timestamp
    "Tc(NoEdited, )",
    // More Jumbo Emoji
    "Tc(MoreJumbo, )",
    // Sticker Size
    "Mp1(Flip(StickerSize, ))",
    // Emoji Packs
    "Look(On(EmojiPacks, ))",
    // No Mosaic
    "NoMosaic()",
    // Show All Message Buttons
    "Tc(AllMessageButtons, )",
    // Sort Reactions
    "Tc(SortReactions, )",
    // Show Roles in Chat
    "RolesInChat()",
    // Role Colors Everywhere
    "RoleColorsEverywhere()",
    // Pin Icon
    "Tc(PinIcon, )",
    // Hide Embed Links
    "Mp1(Flip(HideEmbedLinks, ))",
    // Play videos in messages
    "WebVideos()",
    // Better Backreading
    "Mp5(On(Backread, ))",
    // Remember Reading Position
    "Mq2(On(ReadingPlace, ))",
    // Auto Jump to Message
    "ServerPlugins(Setting(AutoJumpToMessage, ))",
    // Compose Mode
    "ComposePlus(Flip(ComposeMode, ))",
    // Compact Compose
    "Tweak(On(CompactCompose, ))",
    // Reply Ping Control
    "Composing(ReplyPings())",
    // Split Long Messages
    "SplitLongMessages()",
    // Long Messages as Files
    "LongAsFile()",
    // Undo Send
    "Sendguard(Flip(UndoSend, ))",
    // Confirm Mass Mentions
    "Sendguard(Flip(ConfirmMentions, ))",
    // Double Send Guard
    "Mp1(Flip(DoubleSend, ))",
    // Wrong Channel Guard
    "Mp1(Flip(WrongChannel, ))",
    // Scheduled Messages
    "Composing(Scheduled())",
    // Send Timestamps
    "QuickTools(SendTimestamps())",
    // Silent Message Toggle
    "Composing(SilentToggle())",
    // Better Upload Button
    "ComposePlus(Flip(BetterUpload, ))",
    // Auto-Spoiler Uploads
    "Mp1(Flip(AutoSpoiler, ))",
    // No Server Emojis
    "ComposePlus(Flip(NoServerEmoji, ))",
    // Better GIF Picker
    "ComposePlus(Flip(GifFavorites, ))",
    // GIF Provider
    "Mq1(On(GifProvider, ))",
    // Embedded URLs
    "EmbeddedUrls()",
    // Original Images
    "OriginalImages()",
    // Compress Large Files
    "ShrinkFiles()",
    // Fix File Extensions
    "FixFileExtensions()",
    // Save All Attachments
    "SaveAllAttachments()",
    // View Icons
    "ViewIcons()",
    // Copy File Contents
    "CopyFileContents()",
    // PDF Preview
    "PdfPreview()",
    // Office Preview
    "OfficePreview()",
    // ZIP Preview
    "ZipPreview()",
    // Save Tenor GIFs as GIFs
    "Mp1(Flip(TenorGif, ))",
    // Invidious Embeds
    "Mp5(On(Invidious, ))",
    // Open in App
    "OpenInApp()",
];

const PRIVACY: &[&str] = &[
    // Silent Typing
    "ShareTyping()",
    // Freeze Presence
    "Look(On(FreezePresence, ))",
    // No RPC
    "UiTweak(NoRpc, )",
    // Blur NSFW
    "BlurNsfw()",
    // Link Check
    "LinkCheck()",
];

const ADVANCED: &[&str] = &[
    // Skip Confirmations
    "Mp2(On(SkipConfirmations, ))",
    // Confirm First
    "Mp2(On(ConfirmFirst, ))",
    // Context Menu Select Fix
    "ServerPlugins(Setting(ContextMenuSelectFix, ))",
    // Custom Idle
    "UiTweak(CustomIdle, )",
];

const TOOLS: &[&str] = &[
    // Webhook Send
    "Tools(On(WebhookSend, ))",
    // Embed Builder
    "Tools(On(EmbedBuilder, ))",
    // Calendar
    "Tools(On(Calendar, ))",
    // Member Export
    "Tools(On(MemberExport, ))",
    // Message Fetch Timer
    "Tools(On(FetchTimer, ))",
    // Message Statistics
    "Tools(On(MessageStats, ))",
    // Wellbeing
    "Presence(On(Wellbeing, ))",
    // OBS Remote Control
    "Tools(On(ObsRemote, ))",
    // Socket
    "Tools(On(Socket, ))",
    // Surveillance
    "Tools(On(Surveillance, ))",
    // Search Utility
    "Tools(On(SearchUtility, ))",
    // Recent DM Switcher
    "Tools(On(RecentDms, ))",
    // Floating Notes
    "FloatingNotes()",
    // View Raw
    "UiTweak(ViewRaw, )",
    // Decode Base64
    "UiTweak(DecodeBase64, )",
    // Unit Converter
    "UiTweak(UnitConverter, )",
    // Search Selection
    "UiTweak(SearchSelection, )",
    // Anime and Manga Search
    "Mq4(On(AnimeSearch, ))",
    // Aurora RGB Lighting
    "Mq4(On(Aurora, ))",
    // Bot API Explorer
    "Mq5(On(ApiExplorer, ))",
    // Bot Stats
    "Mq5(On(BotStats, ))",
    // Command-Line Actions
    "Mq11(On(CliActions, ))",
    // Discord Status
    "Mp6(On(DiscordStatus, ))",
    // Import from Other Mods
    "Mq9(On(ModImport, ))",
    // MCP Server
    "Mq4(On(Mcp, ))",
    // Memory Ceiling
    "Mq11(On(MemoryCeiling, ))",
    // Regex Tester
    "Mq5(On(RegexTester, ))",
    // Server Archive
    "Mq5(On(Archive, ))",
    // Share Setup
    "Mq9(On(ShareSetup, ))",
    // World Clock
    "Mp6(On(WorldClock, ))",
    // Plugin Playground
    "Mr3(On(Playground, ))",
    // Scriptable Mode
    "Mr4(On(ScriptCli, ))",
    // Headless Mode
    "Mr4(On(Headless, ))",
    // IRC Bridge
    "Mr4(On(IrcBridge, ))",
    // Folder Mirror
    "Mr4(On(FolderMirror, ))",
    // Bot Manager
    "Mr5(On(BotManager, ))",
    // Developer Portal
    "Mr5(On(DevPortal, ))",
];

/// The pages that show plugin cards of their own.
pub const PAGES: [Section; 8] = [
    Section::Appearance,
    Section::Messages,
    Section::Voice,
    Section::Notifications,
    Section::Privacy,
    Section::Security,
    Section::Advanced,
    Section::Tools,
];

/// The page the card whose switch is `flip` shows on, if not Plugins.
/// Asked for every card, each time a page with cards is built.
pub fn home(flip: &Pref) -> Option<Section> {
    static HOMES: LazyLock<HashMap<&str, Section>> = LazyLock::new(|| {
        [
            (Section::Appearance, APPEARANCE),
            (Section::Voice, VOICE),
            (Section::Messages, MESSAGES),
            (Section::Notifications, NOTIFICATIONS),
            (Section::Privacy, PRIVACY),
            (Section::Security, SECURITY),
            (Section::Advanced, ADVANCED),
            (Section::Tools, TOOLS),
        ]
        .into_iter()
        .flat_map(|(section, keys)| keys.iter().map(move |key| (*key, section)))
        .collect()
    });
    HOMES.get(crate::sysplus_safe::key(flip).as_str()).copied()
}
