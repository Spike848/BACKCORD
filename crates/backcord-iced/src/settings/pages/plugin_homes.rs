//! Where plugin cards show besides Plugins' search: those about another
//! page's subject are on that page, under its own Plugins heading (Themes,
//! Messages, Voice & Video, Notifications, Content & Social, Security and
//! Advanced), and the tools on Tools.
//! Plugins keeps the rest, and its search still finds every card. The
//! plug-ins of the batches (`plugin_batches.rs`) name their page themselves,
//! beside their name (`BatchPlugin::home`); the other cards' are here.

use backcord_core::tweaks::Tweak as UiTweak;

use super::{
    Pref, TcSwitch, batches,
    chat_extras_page::{self, Switch as Chat},
    compose_plus::{self, Switch as Compose},
    composing, localedit,
    look_plugins::{self, Look},
    notify_plugins::Setting as Notify,
    presence_plugins::{self, Plugin as Presence},
    quick_tools,
    risky_plugins::{self, Risky},
    sendguard_settings::{self, Switch as Guard},
    server_plugins::{self, Plugin as Server},
    tool_plugins::{self, Tool},
    tweaks::{self, Tweak},
};
use crate::settings::Section;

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
    Some(match flip {
        Pref::CollapsibleUi(..)
        | Pref::UnreadCountBadge(..)
        | Pref::MessagePeek(..)
        | Pref::PlatformIndicators(..)
        | Pref::Look(look_plugins::Setting::On(
            Look::CustomFolderIcons
            | Look::FontLoader
            | Look::LivingAccent
            | Look::SmoothMessages
            | Look::TypingSettings
            | Look::PanelLayout,
            _,
        ))
        | Pref::UiTweak(
            UiTweak::PlainFolderIcon
            | UiTweak::HideChatButtons
            | UiTweak::IrcColors
            | UiTweak::MacButtons
            | UiTweak::WindowTitle
            | UiTweak::LoadingQuotes
            | UiTweak::ThemeSwitcher
            | UiTweak::NoNitroUpsell,
            _,
        )
        | Pref::Tweak(tweaks::Setting::On(
            Tweak::AutoTheme
            | Tweak::CleanChannelNames
            | Tweak::ChannelBadges
            | Tweak::NoRoleHeaders
            | Tweak::MemberCount,
            _,
        )) => Section::Appearance,
        Pref::NoMosaic(..)
        | Pref::RolesInChat(..)
        | Pref::RoleColorsEverywhere(..)
        | Pref::WebVideos(..)
        | Pref::SplitLongMessages(..)
        | Pref::LongAsFile(..)
        | Pref::EmbeddedUrls(..)
        | Pref::OriginalImages(..)
        | Pref::ShrinkFiles(..)
        | Pref::FixFileExtensions(..)
        | Pref::SaveAllAttachments(..)
        | Pref::ViewIcons(..)
        | Pref::CopyFileContents(..)
        | Pref::PdfPreview(..)
        | Pref::OfficePreview(..)
        | Pref::ZipPreview(..)
        | Pref::OpenInApp(..)
        | Pref::Look(look_plugins::Setting::On(Look::EmojiPacks, _))
        | Pref::UiTweak(UiTweak::CustomTimestamps, _)
        | Pref::Tweak(tweaks::Setting::On(Tweak::CompactCompose, _))
        | Pref::Tc(
            TcSwitch::FloorRelative
            | TcSwitch::NoEdited
            | TcSwitch::MoreJumbo
            | TcSwitch::AllMessageButtons
            | TcSwitch::SortReactions
            | TcSwitch::PinIcon,
            _,
        )
        | Pref::ChatExtras(chat_extras_page::Setting::Flip(
            Chat::StickerSize
            | Chat::HideEmbedLinks
            | Chat::DoubleSend
            | Chat::WrongChannel
            | Chat::AutoSpoiler
            | Chat::TenorGif,
            _,
        ))
        | Pref::ComposePlus(compose_plus::Setting::Flip(
            Compose::ComposeMode
            | Compose::BetterUpload
            | Compose::NoServerEmoji
            | Compose::GifFavorites,
            _,
        ))
        | Pref::Composing(
            composing::Setting::ReplyPings(_)
            | composing::Setting::Scheduled(_)
            | composing::Setting::SilentToggle(_),
        )
        | Pref::QuickTools(quick_tools::Setting::SendTimestamps(_))
        | Pref::Sendguard(sendguard_settings::Setting::Flip(
            Guard::UndoSend | Guard::ConfirmMentions,
            _,
        ))
        | Pref::ServerPlugins(server_plugins::Setting(Server::AutoJumpToMessage, _)) => {
            Section::Messages
        }
        Pref::SysplusKeepAwake(..)
        | Pref::CallTimer(..)
        | Pref::VoiceChannelSearch(..)
        | Pref::FriendsInVoice(..)
        | Pref::VcPanelSettings(..)
        | Pref::InstantScreenshare(..)
        | Pref::ForceMono(..)
        | Pref::SoloAudio(..)
        | Pref::UniversalVolume(..)
        | Pref::StereoGuard(..)
        | Pref::IgnoreCalls(..)
        | Pref::CameraSounds(..)
        | Pref::FakeMuteDetector(..)
        | Pref::DisableCameras(..)
        | Pref::VoiceDoubleClick(..)
        | Pref::FullAvatarTiles(..)
        | Pref::ClickToUnmute(..)
        | Pref::VoiceButtons(..)
        | Pref::RandomVoice(..)
        | Pref::MicTestButton(..)
        | Pref::RecordMic(..)
        | Pref::BiggerStreamPreview(..)
        | Pref::SilentCalls(..)
        | Pref::AntiGroupCall(..)
        | Pref::RejoinVoice(..)
        | Pref::Risky(risky_plugins::Setting::On(
            Risky::FollowMe | Risky::Anchor | Risky::AutoClaim | Risky::RecentBan | Risky::ShareBan,
            _,
        )) => Section::Voice,
        Pref::Tweak(tweaks::Setting::On(
            Tweak::VoiceAlerts
            | Tweak::AntiMod
            | Tweak::TypingAlerts
            | Tweak::NoDmWhileStreaming
            | Tweak::XsOverlay
            | Tweak::NoPendingCount,
            _,
        ))
        | Pref::NotifyPlugin(
            Notify::OnePing(_)
            | Notify::MessageNotifier(_)
            | Notify::SilenceUsers(_)
            | Notify::BypassDnd(_)
            | Notify::QuietHours(_)
            | Notify::KeywordNotify(_)
            | Notify::AntiPing(_),
        )
        | Pref::LocalEdit(localedit::Setting::StatusOn(_)) => Section::Notifications,
        Pref::ShareTyping(..)
        | Pref::BlurNsfw(..)
        | Pref::LinkCheck(..)
        | Pref::Look(look_plugins::Setting::On(Look::FreezePresence, _))
        | Pref::UiTweak(UiTweak::NoRpc, _) => Section::Privacy,
        Pref::ClientBlock(..)
        | Pref::Look(look_plugins::Setting::On(
            Look::PasswordProtect | Look::InvisibleChat | Look::LoginWithQr | Look::MetadataScanner,
            _,
        ))
        | Pref::Sendguard(sendguard_settings::Setting::Flip(Guard::SecretGuard, _))
        | Pref::ServerPlugins(server_plugins::Setting(Server::TimeALog, _)) => Section::Security,
        Pref::UiTweak(UiTweak::CustomIdle, _)
        | Pref::ServerPlugins(server_plugins::Setting(Server::ContextMenuSelectFix, _)) => {
            Section::Advanced
        }
        Pref::FloatingNotes(..)
        | Pref::UiTweak(
            UiTweak::ViewRaw
            | UiTweak::DecodeBase64
            | UiTweak::UnitConverter
            | UiTweak::SearchSelection,
            _,
        )
        | Pref::Presence(presence_plugins::Setting::On(Presence::Wellbeing, _))
        | Pref::Tools(tool_plugins::Setting::On(
            Tool::WebhookSend
            | Tool::EmbedBuilder
            | Tool::Calendar
            | Tool::MemberExport
            | Tool::FetchTimer
            | Tool::MessageStats
            | Tool::ObsRemote
            | Tool::Socket
            | Tool::Surveillance
            | Tool::SearchUtility
            | Tool::RecentDms,
            _,
        )) => Section::Tools,
        _ => return batches::home(flip),
    })
}
