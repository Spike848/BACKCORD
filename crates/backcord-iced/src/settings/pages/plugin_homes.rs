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
    "ViewExtras(On(ChatBubbles, ))",
    // High Contrast Focus
    "LookExtras(On(FocusRing, ))",
    // Nitro Client Themes
    "LookExtras(On(NitroThemes, ))",
    // No Minimum Window Size
    "ViewExtras(On(SmallWindow, ))",
    // Settings Theme
    "LookExtras(On(SettingsTheme, ))",
    // Wallpaper Colours
    "LookExtras(On(WallpaperColours, ))",
    // Window Material
    "LookExtras(On(WindowMaterial, ))",
    // Zoom per Account
    "ViewExtras(On(AccountZoom, ))",
    // Animated Background
    "FunExtras(On(Background, ))",
    // Messenger Skin
    "FunExtras(On(Messenger, ))",
    // Retro Discord
    "FunExtras(On(Retro, ))",
    // Server Labels
    "ViewExtras(On(ServerLabels, ))",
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
    "CallRules(On(SleepTimer, ))",
    // Camera Image
    "SoundExtras(On(CameraImage, ))",
    // Controller Navigation
    "LookExtras(On(Controller, ))",
    // Input Mode per Channel
    "CallRules(On(InputModePerChannel, ))",
    // Keep Awake in Calls
    "SysplusKeepAwake()",
    // Soundboard Log
    "CallExtras(On(SoundboardLog, ))",
    // Stream Deck
    "OutsideServices(On(StreamDeck, ))",
    // Taskbar Call Buttons
    "SoundExtras(On(Thumbar, ))",
    // Voice Priority Ducking
    "CallExtras(On(PriorityDucking, ))",
    // Voice State Export
    "SmallTools(On(VoiceExport, ))",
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
    "CallExtras(On(NetworkDiagnostic, ))",
    // Stream Crop
    "SoundExtras(On(StreamCrop, ))",
    // Unmirrored Camera
    "CallRules(On(UnmirroredCamera, ))",
    // Double Call
    "CallTools(On(DoubleCall, ))",
    // Microphone VST Plugins
    "CallTools(On(MicVst, ))",
    // Quiet Call
    "CallTools(On(QuietCall, ))",
    // Voice Relay
    "CallTools(On(VoiceRelay, ))",
    // Hide My Eyes
    "WebExtras(On(HideEyes, ))",
    // Share to a Browser
    "WebExtras(On(BrowserShare, ))",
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
    "ViewExtras(On(MutedBadges, ))",
    // Place Sounds
    "SoundExtras(On(PlaceSounds, ))",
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
    "GuardExtras(On(Lookalike, ))",
    // Mass Mention Shield
    "GuardExtras(On(MentionShield, ))",
    // Authenticator
    "SystemTools(On(Authenticator, ))",
    // Hide Personal Info
    "GuardExtras(On(PrivateInfo, ))",
    // Startup Integrity Check
    "SystemTools(On(Integrity, ))",
    // VLESS Tunnel
    "SystemTools(On(VlessTunnel, ))",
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
    "ChatExtras(Flip(StickerSize, ))",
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
    "ChatExtras(Flip(HideEmbedLinks, ))",
    // Play videos in messages
    "WebVideos()",
    // Better Backreading
    "GuardExtras(On(Backread, ))",
    // Remember Reading Position
    "ComposeExtras(On(ReadingPlace, ))",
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
    "ChatExtras(Flip(DoubleSend, ))",
    // Wrong Channel Guard
    "ChatExtras(Flip(WrongChannel, ))",
    // Scheduled Messages
    "Composing(Scheduled())",
    // Send Timestamps
    "QuickTools(SendTimestamps())",
    // Silent Message Toggle
    "Composing(SilentToggle())",
    // Better Upload Button
    "ComposePlus(Flip(BetterUpload, ))",
    // Auto-Spoiler Uploads
    "ChatExtras(Flip(AutoSpoiler, ))",
    // No Server Emojis
    "ComposePlus(Flip(NoServerEmoji, ))",
    // Better GIF Picker
    "ComposePlus(Flip(GifFavorites, ))",
    // GIF Provider
    "ImageExtras(On(GifProvider, ))",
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
    "ChatExtras(Flip(TenorGif, ))",
    // Invidious Embeds
    "GuardExtras(On(Invidious, ))",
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
    "TextExtras(On(SkipConfirmations, ))",
    // Confirm First
    "TextExtras(On(ConfirmFirst, ))",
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
    "OutsideServices(On(AnimeSearch, ))",
    // Aurora RGB Lighting
    "OutsideServices(On(Aurora, ))",
    // Bot API Explorer
    "InspectTools(On(ApiExplorer, ))",
    // Bot Stats
    "InspectTools(On(BotStats, ))",
    // Command-Line Actions
    "SystemTools(On(CliActions, ))",
    // Discord Status
    "SmallTools(On(DiscordStatus, ))",
    // Import from Other Mods
    "AutomationExtras(On(ModImport, ))",
    // MCP Server
    "OutsideServices(On(Mcp, ))",
    // Memory Ceiling
    "SystemTools(On(MemoryCeiling, ))",
    // Regex Tester
    "InspectTools(On(RegexTester, ))",
    // Server Archive
    "InspectTools(On(Archive, ))",
    // Share Setup
    "AutomationExtras(On(ShareSetup, ))",
    // World Clock
    "SmallTools(On(WorldClock, ))",
    // Plugin Playground
    "FunExtras(On(Playground, ))",
    // Scriptable Mode
    "OutsideWindow(On(ScriptCli, ))",
    // Headless Mode
    "OutsideWindow(On(Headless, ))",
    // IRC Bridge
    "OutsideWindow(On(IrcBridge, ))",
    // Folder Mirror
    "OutsideWindow(On(FolderMirror, ))",
    // Bot Manager
    "DeveloperTools(On(BotManager, ))",
    // Developer Portal
    "DeveloperTools(On(DevPortal, ))",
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
