//! Small plug-ins for profiles and people, each off unless turned on:
//! Always Expand Roles, Always Expand Profiles, Better Joined Date,
//! Friendship Ranks, No Profile Themes, Mutual Group DMs, Relationship
//! Indicators, User Notes, User Flags, Better Role Dot, Last Online and Show Connections. Their switches,
//! kept in `layout.json`, and what they hand the core; what they draw is
//! the profile's (`crate::profile`) and the timeline's
//! (`crate::name_tags`). Everything stays on this PC: none of them tells
//! Discord anything.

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
    AlwaysExpandRoles,
    AlwaysExpandProfiles,
    BetterJoinedDate,
    FriendshipRanks,
    NoProfileThemes,
    MutualGroupDms,
    RelationshipIndicators,
    UserNotes,
    UserFlags,
    BetterRoleDot,
    LastOnline,
    ShowConnections,
}

/// Every one, in the order Plugins lists them.
pub const ALL: [Plugin; 12] = [
    Plugin::AlwaysExpandRoles,
    Plugin::AlwaysExpandProfiles,
    Plugin::BetterJoinedDate,
    Plugin::FriendshipRanks,
    Plugin::NoProfileThemes,
    Plugin::MutualGroupDms,
    Plugin::RelationshipIndicators,
    Plugin::UserNotes,
    Plugin::UserFlags,
    Plugin::BetterRoleDot,
    Plugin::LastOnline,
    Plugin::ShowConnections,
];

impl Plugin {
    /// Its switch as `prefs` keeps it, and its key in `layout.json`.
    fn kept(self, prefs: &mut Prefs) -> (&mut Option<bool>, &'static str) {
        match self {
            Self::AlwaysExpandRoles => (&mut prefs.always_expand_roles, "always_expand_roles"),
            Self::AlwaysExpandProfiles => {
                (&mut prefs.always_expand_profiles, "always_expand_profiles")
            }
            Self::BetterJoinedDate => (&mut prefs.better_joined_date, "better_joined_date"),
            Self::FriendshipRanks => (&mut prefs.friendship_ranks, "friendship_ranks"),
            Self::NoProfileThemes => (&mut prefs.no_profile_themes, "no_profile_themes"),
            Self::MutualGroupDms => (&mut prefs.mutual_group_dms, "mutual_group_dms"),
            Self::RelationshipIndicators => (
                &mut prefs.relationship_indicators,
                "relationship_indicators",
            ),
            Self::UserNotes => (&mut prefs.user_notes, "user_notes"),
            Self::UserFlags => (&mut prefs.user_flags, "user_flags"),
            Self::BetterRoleDot => (&mut prefs.better_role_dot, "better_role_dot"),
            Self::LastOnline => (&mut prefs.last_online, "last_online"),
            Self::ShowConnections => (&mut prefs.show_connections, "show_connections"),
        }
    }

    /// Whether it's on in `prefs`.
    pub fn on(self, prefs: &Prefs) -> bool {
        let kept = match self {
            Self::AlwaysExpandRoles => prefs.always_expand_roles,
            Self::AlwaysExpandProfiles => prefs.always_expand_profiles,
            Self::BetterJoinedDate => prefs.better_joined_date,
            Self::FriendshipRanks => prefs.friendship_ranks,
            Self::NoProfileThemes => prefs.no_profile_themes,
            Self::MutualGroupDms => prefs.mutual_group_dms,
            Self::RelationshipIndicators => prefs.relationship_indicators,
            Self::UserNotes => prefs.user_notes,
            Self::UserFlags => prefs.user_flags,
            Self::BetterRoleDot => prefs.better_role_dot,
            Self::LastOnline => prefs.last_online,
            Self::ShowConnections => prefs.show_connections,
        };
        // Those that only show more of what Discord says are on until
        // turned off.
        kept.unwrap_or(matches!(
            self,
            Self::BetterJoinedDate
                | Self::RelationshipIndicators
                | Self::ShowConnections
                | Self::MutualGroupDms
        ))
    }

    /// Its card's name and what it does, in English for the window to
    /// translate.
    fn card(self) -> (&'static str, &'static str) {
        match self {
            Self::AlwaysExpandRoles => (
                "Always Expand Roles",
                "Profiles show all of someone's roles at once, without the +N that opens the rest.",
            ),
            Self::AlwaysExpandProfiles => (
                "Always Expand Profiles",
                "Clicking someone opens their full profile straight away, rather than the small card.",
            ),
            Self::BetterJoinedDate => (
                "Better Joined Date",
                "Member Since also says how many days ago the account was made and how many days ago they joined the server.",
            ),
            Self::FriendshipRanks => (
                "Friendship Ranks",
                "A badge beside Friends Since on a friend's full profile that says how long you've been friends: from New Friend to Lifelong Friend.",
            ),
            Self::NoProfileThemes => (
                "No Profile Themes",
                "Other people's profiles are drawn in BACKCORD's colours rather than their Nitro profile theme. Yours keeps its own.",
            ),
            Self::MutualGroupDms => (
                "Mutual Group DMs",
                "Profiles list the group DMs you share with the person; a click opens one.",
            ),
            Self::RelationshipIndicators => (
                "Relationship Indicators",
                "A small mark by the author's name on messages: a heart for friends, an arrow for friend requests sent or received, and a ban sign for people you blocked.",
            ),
            Self::UserNotes => (
                "User Notes",
                "Adds Local note to people's menus: a note of any length kept only on this PC, shown on their profile. Discord's own notes are left as they are.",
            ),
            Self::UserFlags => (
                "User Flags",
                "Adds Local label to people's menus: a short label of yours shown beside their name on their messages, only here.",
            ),
            Self::BetterRoleDot => (
                "Better Role Dot",
                "Clicking the coloured dot of a role on a profile copies the role's colour, as #rrggbb.",
            ),
            Self::LastOnline => (
                "Last Online",
                "Under an offline person's name in the DM list, how long ago they were last seen online, as far as BACKCORD saw it since it started.",
            ),
            Self::ShowConnections => (
                "Show Connections",
                "The small profile card shows the accounts someone linked (Spotify, Steam, GitHub and the rest), not only the full profile.",
            ),
        }
    }

    /// Whether the timeline's rows draw it, so they're made again.
    fn in_rows(self) -> bool {
        matches!(self, Self::RelationshipIndicators | Self::UserFlags)
    }
}

/// A switch flipped, as `Pref::ProfilePlugins` carries it.
#[derive(Clone, Copy, Debug)]
pub struct Setting(pub Plugin, pub bool);

/// Hands the core what it decides, as `prefs` keeps them: each off
/// unless turned on.
pub fn apply(prefs: &Prefs) {
    backcord_core::extras::set_always_expand_profiles(Plugin::AlwaysExpandProfiles.on(prefs));
    backcord_core::extras::set_user_notes(Plugin::UserNotes.on(prefs));
    backcord_core::extras::set_user_flags(Plugin::UserFlags.on(prefs));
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
    if plugin == Plugin::LastOnline {
        cx.request(Request::Changed(Shown::Lists));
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
                Pref::ProfilePlugins(Setting(plugin, !on)),
                None,
            )
        })
        .collect()
}

/// Friendship Ranks' rank for a friendship `days` old: its name and how
/// long it takes, in English for the window to translate.
pub fn friendship_rank(days: u64) -> &'static str {
    match days {
        0..30 => "New Friend",
        30..182 => "Friend",
        182..365 => "Good Friend",
        365..730 => "Close Friend",
        730..1825 => "Best Friend",
        _ => "Lifelong Friend",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_starts_off_and_keeps_its_own_field() {
        let mut prefs = Prefs::default();
        for plugin in ALL {
            let everyday = matches!(
                plugin,
                Plugin::BetterJoinedDate
                    | Plugin::RelationshipIndicators
                    | Plugin::ShowConnections
                    | Plugin::MutualGroupDms
            );
            assert_eq!(plugin.on(&prefs), everyday, "{plugin:?}");
            *plugin.kept(&mut prefs).0 = Some(true);
            assert!(plugin.on(&prefs));
        }
        let mut keys: Vec<_> = ALL.map(|plugin| plugin.kept(&mut prefs).1).to_vec();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ALL.len(), "a key each");
    }

    #[test]
    fn ranks_grow_with_the_friendship() {
        assert_eq!(friendship_rank(0), "New Friend");
        assert_eq!(friendship_rank(45), "Friend");
        assert_eq!(friendship_rank(200), "Good Friend");
        assert_eq!(friendship_rank(400), "Close Friend");
        assert_eq!(friendship_rank(1000), "Best Friend");
        assert_eq!(friendship_rank(4000), "Lifelong Friend");
    }
}
