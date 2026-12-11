//! Where plugin cards show besides Plugins' search: those about another
//! page's subject are on that page, under its own Plugins heading (Themes,
//! Voice & Video, Notifications and Security), and the tools on Tools.
//! Plugins keeps the rest, and its search still finds every card. Each card
//! is known by its switch's preference without what it sets
//! (`sysplus_safe::key`), the same in every language.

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
    // Muted Mic Alert
    "Mp4(On(MutedMicAlert, ))",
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
pub const PAGES: [Section; 5] = [
    Section::Appearance,
    Section::Voice,
    Section::Notifications,
    Section::Security,
    Section::Tools,
];

/// The page the card whose switch is `flip` shows on, if not Plugins.
pub fn home(flip: &Pref) -> Option<Section> {
    let key = crate::sysplus_safe::key(flip);
    [
        (Section::Appearance, APPEARANCE),
        (Section::Voice, VOICE),
        (Section::Notifications, NOTIFICATIONS),
        (Section::Security, SECURITY),
        (Section::Tools, TOOLS),
    ]
    .into_iter()
    .find(|(_, keys)| keys.contains(&key.as_str()))
    .map(|(section, _)| section)
}
