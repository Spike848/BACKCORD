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
}

impl Risky {
    pub const ALL: [Risky; 17] = [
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
    ];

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
            Risky::GodMode
            | Risky::FreeWill
            | Risky::PauseForever
            | Risky::NoOnboarding
            | Risky::ImportTokens
            | Risky::Identity
            | Risky::ServerCopier => &[],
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
        }
    }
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
}

/// Starts a job; a notice says how it went.
pub fn run_job(app: &mut crate::app::App, job: Job) -> iced::Task<Message> {
    let notice = |result: Result<String, String>| {
        Message::RiskyNotice(backcord_iced_kit::i18n::t(
            result.unwrap_or_else(|error| error),
        ))
    };
    let (started, work): (&str, _) = match job {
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
    match setting {
        Setting::On(risky, on) => {
            prefs.risky_on.insert(risky.key().to_owned(), on);
            cx.keep("risky_on", &cx.layout.prefs.risky_on);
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
        let mut options = vec![form::note(theme, tr(BAN_RISK))];
        for &(key, example, note) in risky.fields() {
            options.push(
                form::field(theme, key, tr(example), text(prefs, key))
                    .on_input(move |typed| pref(Pref::Risky(Setting::Text(key, typed))))
                    .into(),
            );
            options.push(form::note(theme, tr(note)));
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
                    code.map(|code| Message::Settings(Event::CopyText(code))),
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
            if !matches!(
                risky,
                Risky::GodMode | Risky::FreeWill | Risky::PauseForever | Risky::ProfileThemes
            ) {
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
