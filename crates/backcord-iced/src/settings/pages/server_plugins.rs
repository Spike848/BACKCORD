//! Testcord's message and server plug-ins, each off unless turned on: Auto
//! Jump to Message, Dead Members, Reaction Tracker, Show Badges in Chat,
//! timeAlog, Save User GIFs, Better Invites, Boost Counts, Mutual Server
//! Members, Server Pruner, Context Menu Select Fix and Who Reacted. Their switches, kept
//! in `layout.json`, and what they hand the core; what they do is
//! `crate::server_plugins`'s.

use backcord_iced_kit::i18n::tr;

use super::Pref;
use crate::{
    ctx::{Cx, Pref as Shown, Request},
    layout::Prefs,
    settings::Extra,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plugin {
    AutoJumpToMessage,
    DeadMembers,
    ReactionTracker,
    ShowBadgesInChat,
    TimeALog,
    SaveUserGifs,
    BetterInvites,
    BoostCounts,
    MutualServerMembers,
    ServerPruner,
    ContextMenuSelectFix,
    WhoReacted,
}

/// Every one, in the order Plugins lists them.
pub const ALL: [Plugin; 12] = [
    Plugin::AutoJumpToMessage,
    Plugin::DeadMembers,
    Plugin::ReactionTracker,
    Plugin::ShowBadgesInChat,
    Plugin::TimeALog,
    Plugin::SaveUserGifs,
    Plugin::BetterInvites,
    Plugin::BoostCounts,
    Plugin::MutualServerMembers,
    Plugin::ServerPruner,
    Plugin::ContextMenuSelectFix,
    Plugin::WhoReacted,
];

impl Plugin {
    /// Its switch as `prefs` keeps it, and its key in `layout.json`.
    fn kept(self, prefs: &mut Prefs) -> (&mut Option<bool>, &'static str) {
        match self {
            Self::AutoJumpToMessage => (&mut prefs.auto_jump_to_message, "auto_jump_to_message"),
            Self::DeadMembers => (&mut prefs.dead_members, "dead_members"),
            Self::ReactionTracker => (&mut prefs.reaction_tracker, "reaction_tracker"),
            Self::ShowBadgesInChat => (&mut prefs.show_badges_in_chat, "show_badges_in_chat"),
            Self::TimeALog => (&mut prefs.time_a_log, "time_a_log"),
            Self::SaveUserGifs => (&mut prefs.save_user_gifs, "save_user_gifs"),
            Self::BetterInvites => (&mut prefs.better_invites, "better_invites"),
            Self::BoostCounts => (&mut prefs.boost_counts, "boost_counts"),
            Self::MutualServerMembers => {
                (&mut prefs.mutual_server_members, "mutual_server_members")
            }
            Self::ServerPruner => (&mut prefs.server_pruner, "server_pruner"),
            Self::ContextMenuSelectFix => (
                &mut prefs.context_menu_select_fix,
                "context_menu_select_fix",
            ),
            Self::WhoReacted => (&mut prefs.who_reacted, "who_reacted"),
        }
    }

    /// Whether it's on in `prefs`.
    pub fn on(self, prefs: &Prefs) -> bool {
        let kept = match self {
            Self::AutoJumpToMessage => prefs.auto_jump_to_message,
            Self::DeadMembers => prefs.dead_members,
            Self::ReactionTracker => prefs.reaction_tracker,
            Self::ShowBadgesInChat => prefs.show_badges_in_chat,
            Self::TimeALog => prefs.time_a_log,
            Self::SaveUserGifs => prefs.save_user_gifs,
            Self::BetterInvites => prefs.better_invites,
            Self::BoostCounts => prefs.boost_counts,
            Self::MutualServerMembers => prefs.mutual_server_members,
            Self::ServerPruner => prefs.server_pruner,
            Self::ContextMenuSelectFix => prefs.context_menu_select_fix,
            Self::WhoReacted => prefs.who_reacted,
        };
        // A fix, and those that show more of what Discord says, on until
        // turned off.
        kept.unwrap_or(matches!(
            self,
            Self::ContextMenuSelectFix | Self::BetterInvites | Self::WhoReacted
        ))
    }

    /// Its card's name and what it does, in English for the window to
    /// translate.
    fn card(self) -> (&'static str, &'static str) {
        match self {
            Self::AutoJumpToMessage => (
                "Auto Jump to Message",
                "A new message BACKCORD tells you of (a DM, a mention, a channel set to notify) opens its conversation by itself.",
            ),
            Self::DeadMembers => (
                "Dead Members",
                "A red LEFT by the name on messages of people BACKCORD saw leave the server, or that Discord says are no longer in it.",
            ),
            Self::ReactionTracker => (
                "Reaction Tracker",
                "Counts who reacts to your messages and with which emoji, while BACKCORD runs; someone's menu shows theirs under Their Reactions.",
            ),
            Self::ShowBadgesInChat => (
                "Show Badges in Chat",
                "The author's Discord badges (HypeSquad, Early Supporter, Active Developer and the rest) beside their name on messages.",
            ),
            Self::TimeALog => (
                "timeAlog",
                "Auto Delete and Timed Messages first edit each message to a dot, then delete it, so loggers keep the dot rather than what you wrote.",
            ),
            Self::SaveUserGifs => (
                "Save User GIFs",
                "Adds Save Their GIFs to people's menus: every GIF they sent in the open channel goes to your favourite GIFs.",
            ),
            Self::BetterInvites => (
                "Better Invites",
                "An invite's card also says who made it and when it expires.",
            ),
            Self::BoostCounts => (
                "Boost Counts",
                "Adds Boosters to a server's menu: how many boosts it has, and the boosters BACKCORD knows of with since when they boost.",
            ),
            Self::MutualServerMembers => (
                "Mutual Server Members",
                "Adds Members in Common With to a server's menu: pick another server to list the members both share, as far as BACKCORD has met them.",
            ),
            Self::ServerPruner => (
                "Server Pruner",
                "Bulk Actions' list of servers to leave shows each one's members, channels, unread channels and mentions, and whether it's muted.",
            ),
            Self::ContextMenuSelectFix => (
                "Context Menu Select Fix",
                "Letting go of the right mouse button over a menu's row chooses it, as a left click would.",
            ),
            Self::WhoReacted => (
                "Who Reacted",
                "Each reaction's chip shows the avatars of the first few who reacted, and +N for the rest.",
            ),
        }
    }

    /// Whether the timeline's rows draw it, so they're made again.
    fn in_rows(self) -> bool {
        matches!(
            self,
            Self::DeadMembers | Self::ShowBadgesInChat | Self::BetterInvites | Self::WhoReacted
        )
    }
}

/// A switch flipped, as `Pref::ServerPlugins` carries it.
#[derive(Clone, Copy, Debug)]
pub struct Setting(pub Plugin, pub bool);

/// Hands the core what it decides, as `prefs` keeps them: each off
/// unless turned on.
pub fn apply(prefs: &Prefs) {
    backcord_core::backcord_discord::service::set_edit_before_delete(Plugin::TimeALog.on(prefs));
    backcord_core::backcord_discord::chat_marks::set_reaction_tracker(
        Plugin::ReactionTracker.on(prefs),
    );
}

/// Flips one, keeps it, and hands the core what changed.
pub fn change(Setting(plugin, on): Setting, cx: &mut Cx<'_>) {
    let (kept, key) = plugin.kept(&mut cx.layout.prefs);
    *kept = Some(on);
    cx.keep(key, on);
    apply(&cx.layout.prefs);
    if plugin.in_rows() {
        cx.request(Request::Changed(Shown::Rows));
    }
}

/// Their switches on Plugins: each card's name, what it does, whether it's
/// on, what flips it, and the settings its gear opens (none have any).
pub fn cards(prefs: &Prefs) -> Vec<(&'static str, &'static str, bool, Pref, Option<Extra>)> {
    ALL.into_iter()
        .map(|plugin| {
            let (name, about) = plugin.card();
            let on = plugin.on(prefs);
            (
                tr(name),
                tr(about),
                on,
                Pref::ServerPlugins(Setting(plugin, !on)),
                None,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_starts_off_and_keeps_its_own_field() {
        let mut prefs = Prefs::default();
        for plugin in ALL {
            assert_eq!(
                plugin.on(&prefs),
                matches!(
                    plugin,
                    Plugin::ContextMenuSelectFix | Plugin::BetterInvites | Plugin::WhoReacted
                ),
                "{plugin:?} starts off, but the menu fix and those that show more"
            );
            *plugin.kept(&mut prefs).0 = Some(true);
            assert!(plugin.on(&prefs));
        }
        let mut keys: Vec<_> = ALL.map(|plugin| plugin.kept(&mut prefs).1).to_vec();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ALL.len(), "a key each");
    }

    #[test]
    fn every_card_has_words() {
        for plugin in ALL {
            let (name, about) = plugin.card();
            assert!(!name.is_empty() && about.ends_with('.'), "{plugin:?}");
        }
    }
}
