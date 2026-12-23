//! The risky plug-ins (Testcord 450-497 that BACKCORD does): automations
//! that act with this account on their own, and local god modes. Each is
//! off unless turned on, and says it may get the account banned. Kept in
//! `layout.json` as `risky_on` and `risky_text`, by key, and handed to
//! `backcord_discord::service::automate`, `ready` and the core.

use backcord_core::backcord_discord::{ready, service::automate};
use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Event, Page};
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// The warning each automation's card ends with.
pub const BAN_RISK: &str = "Ban risk: it automates your account.";

/// A risky plug-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risky {
    AutoReact,
    AutoReply,
    DmAway,
    LanguageBlock,
    MultiBan,
    VoiceBan,
    RejoinGuard,
    LockGroup,
    ClanSwitcher,
    GodMode,
    FreeWill,
    PauseForever,
    ProfileThemes,
    NoOnboarding,
    ImportTokens,
    Identity,
    ServerCopier,
    AskToMute,
    AutoDisconnect,
    AutoMute,
    ExitSounds,
    FakeCamera,
    FollowMajority,
    AntiGroup,
    HopOn,
    Rotator,
    StatusInVoice,
    FriendsRemover,
    RelationshipPruner,
    GroupKicker,
    PurgeMessages,
    FollowMe,
    Anchor,
    AutoClaim,
    RecentBan,
    ShareBan,
    SharePerms,
}

impl Risky {
    pub const ALL: [Risky; 37] = [
        Risky::AutoReact,
        Risky::AutoReply,
        Risky::DmAway,
        Risky::LanguageBlock,
        Risky::MultiBan,
        Risky::VoiceBan,
        Risky::RejoinGuard,
        Risky::LockGroup,
        Risky::ClanSwitcher,
        Risky::GodMode,
        Risky::FreeWill,
        Risky::PauseForever,
        Risky::ProfileThemes,
        Risky::NoOnboarding,
        Risky::ImportTokens,
        Risky::Identity,
        Risky::ServerCopier,
        Risky::AskToMute,
        Risky::AutoDisconnect,
        Risky::AutoMute,
        Risky::ExitSounds,
        Risky::FakeCamera,
        Risky::FollowMajority,
        Risky::AntiGroup,
        Risky::HopOn,
        Risky::Rotator,
        Risky::StatusInVoice,
        Risky::FriendsRemover,
        Risky::RelationshipPruner,
        Risky::GroupKicker,
        Risky::PurgeMessages,
        Risky::FollowMe,
        Risky::Anchor,
        Risky::AutoClaim,
        Risky::RecentBan,
        Risky::ShareBan,
        Risky::SharePerms,
    ];

    /// The later automations, whose cards carry no ban warning.
    pub fn quiet(self) -> bool {
        Risky::ALL
            .iter()
            .position(|risky| *risky == self)
            .is_some_and(|at| at >= 17)
            && !matches!(
                self,
                Risky::AutoClaim | Risky::RecentBan | Risky::ShareBan | Risky::SharePerms
            )
            // Its card carries no ban warning either: it only reads the
            // code a bio already has.
            || self == Risky::ProfileThemes
    }

    /// Its key in `risky_on`.
    pub fn key(self) -> &'static str {
        match self {
            Risky::AutoReact => "auto_react",
            Risky::AutoReply => "auto_reply",
            Risky::DmAway => "dm_away",
            Risky::LanguageBlock => "language_block",
            Risky::MultiBan => "multi_ban",
            Risky::VoiceBan => "voice_ban",
            Risky::RejoinGuard => "rejoin_guard",
            Risky::LockGroup => "lock_group",
            Risky::ClanSwitcher => "clan_switcher",
            Risky::GodMode => "god_mode",
            Risky::FreeWill => "free_will",
            Risky::PauseForever => "pause_forever",
            Risky::ProfileThemes => "fake_profile_themes",
            Risky::NoOnboarding => "no_onboarding",
            Risky::ImportTokens => "import_tokens",
            Risky::Identity => "identity",
            Risky::ServerCopier => "server_copier",
            Risky::AskToMute => "ask_to_mute",
            Risky::AutoDisconnect => "auto_disconnect",
            Risky::AutoMute => "auto_mute",
            Risky::ExitSounds => "exit_sounds",
            Risky::FakeCamera => "fake_camera",
            Risky::FollowMajority => "follow_majority",
            Risky::AntiGroup => "anti_group",
            Risky::HopOn => "hop_on",
            Risky::Rotator => "rotator_suite",
            Risky::StatusInVoice => "status_while_active",
            Risky::FriendsRemover => "friends_remover",
            Risky::RelationshipPruner => "relationship_pruner",
            Risky::GroupKicker => "group_kicker",
            Risky::PurgeMessages => "purge_messages",
            Risky::FollowMe => "follow_me",
            Risky::Anchor => "voice_anchor",
            Risky::AutoClaim => "auto_claim",
            Risky::RecentBan => "recent_ban",
            Risky::ShareBan => "share_ban_permission",
            Risky::SharePerms => "share_permissions",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Risky::AutoReact => "Auto React",
            Risky::AutoReply => "Auto Reply",
            Risky::DmAway => "DM Away",
            Risky::LanguageBlock => "Auto Language Block",
            Risky::MultiBan => "Multi-Server Autoban",
            Risky::VoiceBan => "Voice Auto Ban",
            Risky::RejoinGuard => "Rejoin Guard",
            Risky::LockGroup => "Lock Group",
            Risky::ClanSwitcher => "Clan Switcher",
            Risky::GodMode => "Better God Mode",
            Risky::FreeWill => "Permission Free Will",
            Risky::PauseForever => "Pause Invites Forever",
            Risky::ProfileThemes => "Fake Profile Themes",
            Risky::NoOnboarding => "No Onboarding",
            Risky::ImportTokens => "Import Tokens",
            Risky::Identity => "Identity",
            Risky::ServerCopier => "Server Copier",
            Risky::AskToMute => "Ask Me To Mute",
            Risky::AutoDisconnect => "Auto Disconnect",
            Risky::AutoMute => "Auto Mute",
            Risky::ExitSounds => "Exit Sounds",
            Risky::FakeCamera => "Fake Camera",
            Risky::FollowMajority => "Follow Majority",
            Risky::AntiGroup => "Anti Group",
            Risky::HopOn => "Hop On",
            Risky::Rotator => "Rotator Suite",
            Risky::StatusInVoice => "Status While Active",
            Risky::FriendsRemover => "Friends Remover",
            Risky::RelationshipPruner => "Relationship Pruner",
            Risky::GroupKicker => "Group Kicker",
            Risky::PurgeMessages => "Purge Messages",
            Risky::FollowMe => "Follow Me",
            Risky::Anchor => "Anchor",
            Risky::AutoClaim => "Auto Claim",
            Risky::RecentBan => "Recent Ban",
            Risky::ShareBan => "Share Ban Permission",
            Risky::SharePerms => "Share Permissions",
        }
    }

    /// What it does, ending with its warning.
    pub fn about(self) -> &'static str {
        match self {
            Risky::AutoReact => {
                "Reacts on its own to new messages of the people or channels you choose, or that say words you choose; one reaction every 3 seconds at most. Ban risk: it automates your account."
            }
            Risky::AutoReply => {
                "Answers on its own, as a reply, messages in your DMs, and in servers those that mention you, that say words you choose; once every 30 seconds a chat at most. Ban risk: it automates your account."
            }
            Risky::DmAway => {
                "While on, answers each person who writes to you in DMs with your away message, once an hour per person. Ban risk: it automates your account."
            }
            Risky::LanguageBlock => {
                "Blocks on its own whoever, outside your friends, writes to you in DMs mostly in a writing system you choose (Cyrillic, Arabic, Chinese/Japanese, Korean, Hindi, Greek, Hebrew, Thai). Ban risk: it automates your account."
            }
            Risky::MultiBan => {
                "When someone is banned in one of the servers you list, bans them in the others you list where you may ban. Ban risk: it automates your account."
            }
            Risky::VoiceBan => {
                "Whoever you list who joins the voice channel you're in is disconnected, and denied Connect there, where you may (custom voice channels you own). Ban risk: it automates your account."
            }
            Risky::RejoinGuard => {
                "Whoever joins the voice channel you're in again and again (as many times a minute as you choose) is disconnected and denied Connect there, where you may. Ban risk: it automates your account."
            }
            Risky::LockGroup => {
                "In group DMs you own, whoever someone else adds is taken out again; those you add from BACKCORD stay. Ban risk: it automates your account."
            }
            Risky::ClanSwitcher => {
                "Wears the server tags of the servers you list in turn, changing every so many minutes (5 at least). Ban risk: it automates your account."
            }
            Risky::GodMode => {
                "Shows every server as if you had every permission: all buttons and menus, here only. Discord still refuses what you may not do. It takes hold as Discord's next updates come."
            }
            Risky::FreeWill => {
                "Lifts the role order's limits on roles and members in server settings and menus, here only: you may try to edit roles and people above you. Discord still refuses what you may not do."
            }
            Risky::PauseForever => {
                "Adds Forever to the pauses of Security Actions (Invites in server settings): invites stay off until you enable them, through the server's old INVITES_DISABLED feature, which Discord no longer offers."
            }
            Risky::ProfileThemes => {
                "Profile themes without Nitro: the two colours you choose go in your bio as invisible 3y3 code, and profiles with such a code show its theme here. Only those with this plug-in (here or in Vencord-like clients) see yours."
            }
            Risky::NoOnboarding => {
                "A server you join that only asks its onboarding questions doesn't stop you: the questions it requires get their first choice, sent at once. Change them later with Channels & Roles in the server's menu. Ban risk: it automates your account."
            }
            Risky::ImportTokens => {
                "Paste several Discord tokens at once: each that Discord accepts becomes a saved account in Switch Accounts, to sign in with a click. Tokens stay in the system's credential store, never in BACKCORD's settings. Ban risk: it automates your account."
            }
            Risky::Identity => {
                "A button in its settings gives your profile a made-up persona with one click: a random display name, bio and pronouns. Ban risk: it automates your account."
            }
            Risky::ServerCopier => {
                "Adds Copy Server to a server's menu: a new server of yours with its categories, channels, roles, permissions, icon and up to 50 emoji, one request every 3 seconds. Ban risk: it automates your account."
            }
            Risky::AskToMute => {
                "When a server mutes you in voice you mute yourself too, and the server mute is lifted where you may mute members."
            }
            Risky::AutoDisconnect => {
                "Leaves the voice channel you're in as soon as one of the people you list joins it."
            }
            Risky::AutoMute => {
                "Mutes you in voice after you haven't spoken for the minutes you choose, or as someone outside your friends joins your channel."
            }
            Risky::ExitSounds => {
                "Plays the soundboard sound you choose as you leave a voice channel, then leaves."
            }
            Risky::FakeCamera => {
                "Others in voice see your camera on while nothing is filmed. For fake games and streams in your activity, see Custom Activity."
            }
            Risky::FollowMajority => {
                "When most of the people in your voice channel move to another channel of the server, you move there too."
            }
            Risky::AntiGroup => {
                "Leaves at once, silently, every group DM someone else adds you to, but those of people you list."
            }
            Risky::HopOn => {
                "Opens a page in the browser when a message, in a channel you choose or anywhere, matches a pattern."
            }
            Risky::Rotator => {
                "Wears your bios, pronouns, display names, server nicknames and avatars in turn, changing every so many minutes."
            }
            Risky::StatusInVoice => {
                "Changes your status while you're in voice, and gives the one before back as you leave."
            }
            Risky::FriendsRemover => {
                "A button in its settings removes all your friends but those you list."
            }
            Risky::RelationshipPruner => {
                "Buttons in its settings remove your friends and leave your servers, but those you list."
            }
            Risky::GroupKicker => {
                "A button in its settings takes everyone out of a group DM you own."
            }
            Risky::PurgeMessages => {
                "A button in its settings deletes a channel's latest messages: anyone's where you may manage messages, else yours."
            }
            Risky::FollowMe => {
                "Follow Me in someone's menu: whenever you join or change voice channel in a server, they're moved along into yours. Only where you may move members; the menu item shows only there."
            }
            Risky::Anchor => {
                "Anchor in someone's menu: while you're both in voice, whenever you're in another channel than theirs (moved, or they changed), you go back to theirs."
            }
            Risky::AutoClaim => {
                "In the servers you list, claims a temporary voice channel a voice bot made: as you join one whose owner isn't in it, or as its owner leaves while you're in it, the bot's claim command goes in the channel's chat. Channels named as a server's own (VC 1, VC 2...) are left alone. Ban risk: it automates your account."
            }
            Risky::RecentBan => {
                "In a temporary voice channel you own, Alt+Z voice-bans whoever joined it last, and Alt+S kicks them, with the voice bot's commands sent in the channel's chat; friends are skipped. Ban risk: it automates your account."
            }
            Risky::ShareBan => {
                "Share Ban Permission in someone's menu lets them voice-ban from your account: as they write the prefix and a user ID in a voice channel's chat, your account sends the voice bot's ban command there; 3 at most every 30 seconds each, never the same person twice. Ban risk: it automates your account."
            }
            Risky::SharePerms => {
                "Lets the people you grant moderate as you: in a DM with you, or in the server granted, +timeout ID 10m, +untimeout, +kick, +ban, +unban, +rename ID name, +addrole ID role, +mute, +unmute, +disconnect and +move ID (to their voice channel) are done by your account, where you may; a ✅ or ❌ on their message answers. Ban risk: it automates your account."
            }
        }
    }

    /// Its settings: each key in `risky_text`, its example and its note.
    pub fn fields(self) -> &'static [(&'static str, &'static str, &'static str)] {
        match self {
            Risky::AutoReact => &[(
                "auto_react_rules",
                "user:123456789012345678 👍; channel:123456789012345678 🔥; good morning ☀️",
                "Rules apart by ;: user:ID emoji, channel:ID emoji, or words emoji. A custom emoji is name:id.",
            )],
            Risky::AutoReply => &[(
                "auto_reply_rules",
                "hello => Hi! I'll answer soon; * => I'm busy",
                "Rules apart by ;: words => answer. * answers any message.",
            )],
            Risky::DmAway => &[(
                "dm_away_text",
                "I'm away right now, I'll answer later.",
                "The answer.",
            )],
            Risky::LanguageBlock => &[(
                "language_block_scripts",
                "cyrillic, arabic",
                "Writing systems apart by commas: cyrillic, arabic, cjk, korean, hindi, greek, hebrew, thai.",
            )],
            Risky::MultiBan => &[(
                "multi_ban_servers",
                "123456789012345678, 987654321098765432",
                "Server IDs separated by commas; two at least.",
            )],
            Risky::VoiceBan => &[(
                "voice_ban_people",
                "123456789012345678, 987654321098765432",
                "User IDs separated by commas.",
            )],
            Risky::RejoinGuard => &[("rejoin_guard_times", "3", "Joins a minute; 2 at least.")],
            Risky::LockGroup => &[(
                "lock_group_ids",
                "123456789012345678",
                "Group DM IDs separated by commas; empty locks every group you own.",
            )],
            Risky::ClanSwitcher => &[
                (
                    "clan_switcher_servers",
                    "123456789012345678, 987654321098765432",
                    "IDs of servers whose tag you may wear, separated by commas; two at least.",
                ),
                (
                    "clan_switcher_minutes",
                    "30",
                    "Minutes between changes; 5 at least.",
                ),
            ],
            Risky::ProfileThemes => &[
                (
                    "fake_theme_primary",
                    "#5865f2",
                    "The primary colour, as #rrggbb.",
                ),
                (
                    "fake_theme_accent",
                    "#eb459e",
                    "The accent colour, as #rrggbb.",
                ),
            ],
            Risky::AutoDisconnect => &[(
                "auto_disconnect_people",
                "123456789012345678, 987654321098765432",
                "User IDs separated by commas.",
            )],
            Risky::AutoMute => &[
                (
                    "auto_mute_minutes",
                    "10",
                    "Minutes without speaking before muting; 0 for never.",
                ),
                (
                    "auto_mute_strangers",
                    "yes",
                    "yes also mutes you as someone outside your friends joins.",
                ),
            ],
            Risky::ExitSounds => &[(
                "exit_sound",
                "Bye Bye",
                "The soundboard sound's name, or its ID.",
            )],
            Risky::AntiGroup => &[(
                "anti_group_spared",
                "123456789012345678",
                "User IDs whose groups you stay in, separated by commas.",
            )],
            Risky::HopOn => &[(
                "hop_on_rules",
                "channel:123456789012345678 drop \\d+ => https://example.com",
                "Rules apart by ;;: [channel:ID] pattern => page. The pattern is a regular expression, case aside; a rule opens its page at most every 30 seconds.",
            )],
            Risky::Rotator => &[
                (
                    "rotator_bios",
                    "Bio one | Bio two",
                    "Bios in turn, apart by |.",
                ),
                (
                    "rotator_pronouns",
                    "he/him | they/them",
                    "Pronouns in turn, apart by |.",
                ),
                (
                    "rotator_names",
                    "Name one | Name two",
                    "Display names in turn, apart by |.",
                ),
                (
                    "rotator_nicks",
                    "Nick one | Nick two",
                    "Server nicknames in turn, apart by |.",
                ),
                (
                    "rotator_nick_servers",
                    "123456789012345678",
                    "IDs of the servers whose nickname turns, separated by commas.",
                ),
                (
                    "rotator_avatars",
                    "/home/me/one.png | /home/me/two.gif",
                    "Avatars in turn: picture files' full paths (PNG, JPEG, GIF or WebP), apart by |. Discord takes only a few avatar changes an hour.",
                ),
                (
                    "rotator_minutes",
                    "10",
                    "Minutes between changes; 1 at least.",
                ),
            ],
            Risky::StatusInVoice => &[(
                "status_in_voice",
                "dnd",
                "The status in voice: dnd, idle or invisible.",
            )],
            Risky::FriendsRemover => &[(
                "friends_keep",
                "123456789012345678",
                "Friends to keep: user IDs separated by commas.",
            )],
            Risky::RelationshipPruner => &[
                (
                    "friends_keep",
                    "123456789012345678",
                    "Friends to keep: user IDs separated by commas.",
                ),
                (
                    "servers_keep",
                    "123456789012345678",
                    "Servers to stay in: IDs separated by commas. Servers you own stay anyway.",
                ),
            ],
            Risky::GroupKicker => &[(
                "group_kicker_id",
                "123456789012345678",
                "The group DM's ID; you must own it.",
            )],
            Risky::PurgeMessages => &[
                ("purge_channel", "123456789012345678", "The channel's ID."),
                ("purge_count", "100", "How many of its latest messages."),
            ],
            Risky::FollowMe => &[(
                FOLLOW_ME_PEOPLE,
                "123456789012345678, 987654321098765432",
                "User IDs moved along, separated by commas; Follow Me in someone's menu adds or removes them.",
            )],
            Risky::Anchor => &[(
                ANCHOR_PERSON,
                "123456789012345678",
                "The user ID you're anchored to; Anchor in someone's menu sets or clears it.",
            )],
            Risky::AutoClaim => &[
                (
                    "auto_claim_servers",
                    "123456789012345678, 987654321098765432",
                    "Server IDs where it claims, separated by commas.",
                ),
                (
                    "auto_claim_command",
                    "!voice-claim",
                    "The command the voice bot claims with.",
                ),
            ],
            Risky::RecentBan => &[
                (
                    "recent_ban_command",
                    "!voice-ban",
                    "The voice bot's ban command, followed by the user ID.",
                ),
                (
                    "recent_kick_command",
                    "!voice-kick",
                    "The voice bot's kick command, followed by the user ID.",
                ),
            ],
            Risky::ShareBan => &[
                (
                    SHARE_BAN_PEOPLE,
                    "123456789012345678, 987654321098765432",
                    "User IDs who may ask, separated by commas; Share Ban Permission in someone's menu adds or removes them.",
                ),
                (
                    "share_ban_prefix",
                    "!vb",
                    "What they write before the user ID.",
                ),
                (
                    "share_ban_command",
                    "!voice-ban",
                    "The voice bot's ban command sent for them.",
                ),
            ],
            Risky::SharePerms => &[(
                "share_permissions_grants",
                "123456789012345678 987654321098765432 until:2026-12-31 uses:5 perms:kick,timeout",
                "One grant a line: the user ID, the server ID and perms: with what it allows, from timeout, kick, ban, rename, addrole, mute, disconnect, move, or all. Then, if you like, channel:ID (there only), until:YYYY-MM-DD and uses:N (each command; 0 for no limit). Without perms: a grant does nothing, and nobody can give themselves a role.",
            )],
            Risky::GodMode
            | Risky::FreeWill
            | Risky::PauseForever
            | Risky::NoOnboarding
            | Risky::ImportTokens
            | Risky::Identity
            | Risky::ServerCopier
            | Risky::AskToMute
            | Risky::FakeCamera
            | Risky::FollowMajority => &[],
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Risky::AutoReact | Risky::AutoReply | Risky::DmAway => PluginGroup::Writing,
            Risky::LanguageBlock | Risky::LockGroup => PluginGroup::People,
            Risky::MultiBan
            | Risky::GodMode
            | Risky::FreeWill
            | Risky::PauseForever
            | Risky::NoOnboarding
            | Risky::ServerCopier => PluginGroup::Servers,
            Risky::VoiceBan | Risky::RejoinGuard => PluginGroup::Voice,
            Risky::ClanSwitcher | Risky::ProfileThemes | Risky::Identity => PluginGroup::Profile,
            Risky::ImportTokens => PluginGroup::Tools,
            Risky::AskToMute
            | Risky::AutoDisconnect
            | Risky::AutoMute
            | Risky::ExitSounds
            | Risky::FakeCamera
            | Risky::FollowMajority
            | Risky::StatusInVoice
            | Risky::FollowMe
            | Risky::Anchor
            | Risky::AutoClaim
            | Risky::RecentBan
            | Risky::ShareBan => PluginGroup::Voice,
            Risky::SharePerms => PluginGroup::Servers,
            Risky::AntiGroup
            | Risky::FriendsRemover
            | Risky::RelationshipPruner
            | Risky::GroupKicker => PluginGroup::People,
            Risky::HopOn | Risky::PurgeMessages => PluginGroup::Reading,
            Risky::Rotator => PluginGroup::Profile,
        }
    }
}

/// Follow Me's people, and Anchor's person, in `risky_text`.
pub const FOLLOW_ME_PEOPLE: &str = "follow_me_people";
pub const ANCHOR_PERSON: &str = "anchor_person";
/// Share Ban Permission's people, in `risky_text`.
pub const SHARE_BAN_PEOPLE: &str = "share_ban_people";

/// A risky plug-in's setting as written, for the menus that change it.
pub fn risky_text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    text(prefs, key)
}

/// Changes a risky plug-in's setting from outside its card, as typing it
/// there does.
pub fn set_text(app: &mut crate::app::App, key: &'static str, written: String) {
    app.layout.prefs.risky_text.insert(key.to_owned(), written);
    let mut kept = app.layout.prefs.risky_text.clone();
    kept.remove(TOKENS_DRAFT);
    crate::layout::store(app.client.root(), "risky_text", kept);
    apply(&app.layout.prefs);
}

/// Whether `risky` is on.
pub fn is_on(prefs: &Prefs, risky: Risky) -> bool {
    prefs.risky_on.get(risky.key()).copied().unwrap_or(false)
}

/// A setting as written.
fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.risky_text.get(key).map_or("", String::as_str)
}

/// Fake Profile Themes' code for the colours chosen, when both are colours.
pub fn theme_code(prefs: &Prefs) -> Option<String> {
    let color = |key| {
        let hex = text(prefs, key).trim().trim_start_matches('#');
        (hex.len() == 6 && u32::from_str_radix(hex, 16).is_ok()).then(|| hex.to_lowercase())
    };
    let (primary, accent) = (color("fake_theme_primary")?, color("fake_theme_accent")?);
    Some(backcord_core::backcord_discord::profile::to_3y3(&format!(
        "[#{primary},#{accent}]"
    )))
}

/// Import Tokens' field, kept only in memory.
const TOKENS_DRAFT: &str = "import_tokens_draft";

/// A risky plug-in's one-off job.
#[derive(Clone, Debug)]
pub enum Job {
    ImportTokens,
    Identity,
    /// Server Copier, of a server by its id.
    CopyServer(String),
    /// Friends Remover, Relationship Pruner, Group Kicker and Purge
    /// Messages' buttons, and their Stop.
    Mass(super::risky_mass::Mass),
}

/// Starts a job; a notice says how it went.
pub fn run_job(app: &mut crate::app::App, job: Job) -> iced::Task<Message> {
    let notice = |result: Result<String, String>| {
        Message::RiskyNotice(backcord_iced_kit::i18n::t(
            result.unwrap_or_else(|error| error),
        ))
    };
    let (started, work): (&str, _) = match job {
        Job::Mass(mass) => return super::risky_mass::run(app, mass),
        Job::ImportTokens => {
            if !is_on(&app.layout.prefs, Risky::ImportTokens) {
                return iced::Task::none();
            }
            let tokens = app
                .layout
                .prefs
                .risky_text
                .remove(TOKENS_DRAFT)
                .unwrap_or_default();
            (
                "Importing the tokens...",
                iced::Task::perform(backcord_core::risky_tools::import_tokens(tokens), notice),
            )
        }
        Job::Identity => {
            if !is_on(&app.layout.prefs, Risky::Identity) {
                return iced::Task::none();
            }
            (
                "Making up a persona...",
                iced::Task::perform(backcord_core::risky_tools::random_identity(), notice),
            )
        }
        Job::CopyServer(guild) => {
            if !is_on(&app.layout.prefs, Risky::ServerCopier) {
                return iced::Task::none();
            }
            (
                "Copying the server: it takes a while...",
                iced::Task::perform(backcord_core::risky_tools::copy_server(guild), notice),
            )
        }
    };
    iced::Task::batch([
        iced::Task::done(Message::RiskyNotice(tr(started).to_owned())),
        work,
    ])
}

/// A risky plug-in's setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Risky, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let mut announce = false;
    match setting {
        Setting::On(risky, on) => {
            prefs.risky_on.insert(risky.key().to_owned(), on);
            cx.keep("risky_on", &cx.layout.prefs.risky_on);
            // Fake Camera: `apply` sets the video, then the call hears.
            announce = risky == Risky::FakeCamera;
        }
        Setting::Text(key, text) => {
            prefs.risky_text.insert(key.to_owned(), text);
            // Tokens being pasted never go to disk.
            let mut kept = cx.layout.prefs.risky_text.clone();
            kept.remove(TOKENS_DRAFT);
            cx.keep("risky_text", kept);
        }
    }
    apply(&cx.layout.prefs);
    if announce {
        cx.client
            .dispatch(backcord_core::application::Action::Voice(
                backcord_core::voice::Command::Announce,
            ));
    }
}

/// What to say as BACKCORD starts when a grant of Share Permissions does
/// nothing: one without `perms:` allowed everything once.
pub fn idle_shares_notice(prefs: &Prefs) -> Option<&'static str> {
    (is_on(prefs, Risky::SharePerms)
        && !automate::idle_shares(text(prefs, "share_permissions_grants")).is_empty())
    .then(|| {
        tr(
            "Some Share Permissions grants no longer work: each must now say what it allows, with perms:. Its settings show which.",
        )
    })
}

/// Hands Discord's side the risky plug-ins as `prefs` has them.
pub fn apply(prefs: &Prefs) {
    let on = |risky| is_on(prefs, risky);
    let number = |key, default: u64| text(prefs, key).trim().parse().unwrap_or(default);
    automate::configure(|config| {
        config.react = if on(Risky::AutoReact) {
            automate::parse_reacts(text(prefs, "auto_react_rules"))
        } else {
            Vec::new()
        };
        config.reply = if on(Risky::AutoReply) {
            automate::parse_replies(text(prefs, "auto_reply_rules"))
        } else {
            Vec::new()
        };
        config.away = on(Risky::DmAway).then(|| {
            let away = text(prefs, "dm_away_text").trim();
            if away.is_empty() {
                "I'm away right now, I'll answer later.".to_owned()
            } else {
                away.to_owned()
            }
        });
        config.scripts = if on(Risky::LanguageBlock) {
            automate::parse_scripts(text(prefs, "language_block_scripts"))
        } else {
            Vec::new()
        };
        config.ban_servers = if on(Risky::MultiBan) {
            automate::parse_ids(text(prefs, "multi_ban_servers"))
        } else {
            Vec::new()
        };
        config.voice_banned = if on(Risky::VoiceBan) {
            automate::parse_ids(text(prefs, "voice_ban_people"))
        } else {
            Vec::new()
        };
        config.rejoins =
            on(Risky::RejoinGuard).then(|| number("rejoin_guard_times", 3).clamp(2, 100) as u32);
        config.locked =
            on(Risky::LockGroup).then(|| automate::parse_ids(text(prefs, "lock_group_ids")));
        if on(Risky::ClanSwitcher) {
            config.clans = automate::parse_ids(text(prefs, "clan_switcher_servers"));
            config.clan_minutes =
                number("clan_switcher_minutes", 30).max(automate::CLAN_MIN_MINUTES);
        } else {
            config.clans = Vec::new();
            config.clan_minutes = 0;
        }
    });
    super::risky_mass::apply(prefs);
    ready::set_god_mode(on(Risky::GodMode));
    ready::set_free_will(on(Risky::FreeWill));
    backcord_core::extras::set_pause_forever(on(Risky::PauseForever));
    backcord_core::extras::set_no_onboarding(on(Risky::NoOnboarding));
    backcord_core::backcord_discord::profile::set_fake_themes(on(Risky::ProfileThemes));
}

impl<'a> Page<'a> {
    /// The risky plug-ins' cards.
    pub(super) fn risky_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Risky::ALL
            .iter()
            .map(|risky| {
                let on = is_on(prefs, *risky);
                let settings = (!risky.fields().is_empty()
                    || matches!(risky, Risky::ImportTokens | Risky::Identity))
                .then_some(Extra::Risky(*risky));
                self.plugin(
                    tr(risky.name()),
                    tr(risky.about()),
                    on,
                    Pref::Risky(Setting::On(*risky, !on)),
                    settings,
                )
            })
            .collect()
    }

    /// A risky plug-in's settings, as its dialog shows them.
    pub(super) fn risky_extra(
        self,
        risky: Risky,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options = if risky.quiet() {
            Vec::new()
        } else {
            vec![form::note(theme, tr(BAN_RISK))]
        };
        for &(key, example, note) in risky.fields() {
            options.push(
                form::field(theme, key, tr(example), text(prefs, key))
                    .on_input(move |typed| pref(Pref::Risky(Setting::Text(key, typed))))
                    .into(),
            );
            options.push(form::note(theme, tr(note)));
        }
        options.extend(super::risky_mass::buttons(
            &self.cx,
            &self.s.mass_word,
            risky,
        ));
        if risky == Risky::SharePerms {
            let idle = automate::idle_shares(text(prefs, "share_permissions_grants"));
            if !idle.is_empty() {
                options.push(form::note(
                    theme,
                    tr(
                        "These grants do nothing: each needs perms: with what it allows, and a channel:, until: or uses: that can be read.",
                    ),
                ));
                for line in idle {
                    options.push(form::note(theme, line.to_owned()));
                }
            }
            let notes = automate::share_notes();
            if !notes.is_empty() {
                options.push(form::heading(theme, tr("LAST COMMANDS")));
                for note in notes.into_iter().rev().take(10) {
                    options.push(form::note(theme, note));
                }
            }
        }
        if risky == Risky::ImportTokens {
            let draft = text(prefs, TOKENS_DRAFT);
            options.push(
                form::field(
                    theme,
                    TOKENS_DRAFT,
                    tr("Tokens, one a line or apart by spaces"),
                    draft,
                )
                .secure(true)
                .on_input(|typed| pref(Pref::Risky(Setting::Text(TOKENS_DRAFT, typed))))
                .into(),
            );
            options.push(
                action(
                    theme,
                    tr("Import"),
                    Kind::Primary,
                    (is_on(prefs, risky) && !draft.trim().is_empty())
                        .then_some(Message::RiskyJob(Job::ImportTokens)),
                )
                .into(),
            );
            options.push(form::note(
                theme,
                tr("Up to 20 at once, one every 3 seconds. The plug-in must be on."),
            ));
        }
        if risky == Risky::Identity {
            options.push(
                action(
                    theme,
                    tr("Make Up a Persona Now"),
                    Kind::Primary,
                    is_on(prefs, risky).then_some(Message::RiskyJob(Job::Identity)),
                )
                .into(),
            );
            options.push(form::note(
                theme,
                tr("Your display name, bio and pronouns change at once; the plug-in must be on."),
            ));
        }
        if risky == Risky::ProfileThemes {
            let code = theme_code(prefs);
            options.push(
                action(
                    theme,
                    tr("Copy Code for Your Bio"),
                    Kind::Primary,
                    code.map(|code| Message::Settings(Event::CopyText(code, "Copied"))),
                )
                .into(),
            );
            options.push(form::note(
                theme,
                tr("Paste it anywhere in your bio, in the profile editor, and save: it doesn't show."),
            ));
        }
        (tr(risky.name()), tr(risky.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_risky_plugin_is_off_and_warns() {
        let prefs = Prefs::default();
        for risky in Risky::ALL {
            assert!(!is_on(&prefs, risky), "{risky:?}");
            if !risky.quiet()
                && !matches!(
                    risky,
                    Risky::GodMode | Risky::FreeWill | Risky::PauseForever | Risky::ProfileThemes
                )
            {
                assert!(risky.about().ends_with(BAN_RISK), "{risky:?}");
            }
        }
        let mut keys: Vec<&str> = Risky::ALL.iter().map(|risky| risky.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Risky::ALL.len());
    }

    #[test]
    fn the_theme_code_hides_both_colours() {
        let mut prefs = Prefs::default();
        assert_eq!(theme_code(&prefs), None);
        prefs
            .risky_text
            .insert("fake_theme_primary".into(), "#FF0000".into());
        prefs
            .risky_text
            .insert("fake_theme_accent".into(), "00ff80".into());
        let code = theme_code(&prefs).expect("a code");
        let (colors, shown) =
            backcord_core::backcord_discord::profile::hidden_theme(&code).expect("a theme");
        assert_eq!(colors, [0xFF0000, 0x00FF80]);
        assert!(shown.is_empty());
    }
}
