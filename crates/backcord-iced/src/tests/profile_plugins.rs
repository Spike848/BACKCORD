//! The profile and people plug-ins: off as they start, their switches,
//! and what they work out for the profile, the menus, the timeline and the
//! DM list.

use backcord_core::{
    application::AppState,
    chat::{Blocked, FriendRequest},
};

use super::preview;
use crate::{
    app::Message,
    name_tags::{self, Bond},
    person_menu,
    settings::{
        Event, Pref,
        profile_plugins::{ALL, Plugin, Setting},
    },
};

#[test]
fn they_start_off_and_their_switches_keep_them() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(
        crate::settings::Section::Extras,
    )));
    for plugin in ALL {
        let everyday = matches!(
            plugin,
            Plugin::BetterJoinedDate
                | Plugin::RelationshipIndicators
                | Plugin::ShowConnections
                | Plugin::MutualGroupDms
        );
        assert_eq!(plugin.on(&app.layout.prefs), everyday, "{plugin:?}");
    }
    // Those that only change how a profile is drawn.
    for plugin in [
        Plugin::AlwaysExpandRoles,
        Plugin::BetterJoinedDate,
        Plugin::FriendshipRanks,
        Plugin::NoProfileThemes,
        Plugin::MutualGroupDms,
        Plugin::BetterRoleDot,
    ] {
        let _ = app.update(Message::Settings(Event::Pref(Pref::ProfilePlugins(
            Setting(plugin, true),
        ))));
        assert!(plugin.on(&app.layout.prefs), "{plugin:?} on");
        let _ = app.update(Message::Settings(Event::Pref(Pref::ProfilePlugins(
            Setting(plugin, false),
        ))));
        assert!(!plugin.on(&app.layout.prefs), "{plugin:?} off again");
    }
    for name in [
        "Always Expand Roles",
        "Relationship Indicators",
        "Last Online",
    ] {
        let _ = app.update(Message::Settings(Event::PluginSearch(name.into())));
        assert!(super::shows(&app, name), "{name}'s card on Plugins");
    }
}

#[test]
fn copy_anything_finds_the_status_link_and_the_theme_colours() {
    assert_eq!(
        person_menu::first_link("listening on https://open.spotify.com/x, come!").as_deref(),
        Some("https://open.spotify.com/x")
    );
    assert_eq!(person_menu::first_link("no links here"), None);
    assert_eq!(person_menu::first_link("just https://"), None);
    assert_eq!(
        person_menu::profile_colors([0x5865f2, 0x00ff_00aa]),
        "#5865f2, #ff00aa"
    );
    assert_eq!(crate::profile::body::role_colour(0x00e6_7e22), "#e67e22");
}

#[test]
fn the_blocked_search_matches_names_usernames_and_ids() {
    let blocked = |id: &str, name: &str, username: Option<&str>| Blocked {
        id: id.into(),
        name: name.into(),
        username: username.map(Into::into),
        avatar: None,
    };
    let list = [
        blocked("1", "Spammer Sam", Some("sam99")),
        blocked("2", "Troll", None),
        blocked("3", "Ann", Some("annie")),
    ];
    let names = |query: &str| {
        crate::settings::blocked_matching(&list, query)
            .into_iter()
            .map(|person| person.name.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(""), ["Spammer Sam", "Troll", "Ann"]);
    assert_eq!(names("  SAM "), ["Spammer Sam"]);
    assert_eq!(names("annie"), ["Ann"]);
    assert_eq!(names("2"), ["Troll"]);
    assert!(names("nobody").is_empty());
}

#[test]
fn relationship_indicators_tell_friends_requests_and_the_blocked() {
    let mut state = AppState::default();
    state.discord_user = Some("10".into());
    state.discord_friends = vec!["11".to_owned()].into();
    let request = |id: &str, incoming| FriendRequest {
        id: id.into(),
        name: id.into(),
        username: None,
        avatar: None,
        incoming,
        spam: false,
        since: None,
    };
    state.friend_requests = vec![request("12", true), request("13", false)];
    state.discord_blocked = vec![Blocked {
        id: "14".into(),
        name: "Troll".into(),
        username: None,
        avatar: None,
    }];
    assert_eq!(name_tags::bond(&state, "10"), None, "not oneself");
    assert_eq!(name_tags::bond(&state, "11"), None, "a friend has no mark");
    assert_eq!(name_tags::bond(&state, "12"), Some(Bond::Incoming));
    assert_eq!(name_tags::bond(&state, "13"), Some(Bond::Outgoing));
    assert_eq!(name_tags::bond(&state, "14"), Some(Bond::Blocked));
    assert_eq!(name_tags::bond(&state, "15"), None, "a stranger");
}

#[test]
fn last_online_and_joined_days_are_worded() {
    use crate::sidebar::last_online_words;
    let minute = 60_000;
    assert_eq!(last_online_words(1000, 1000), "Last online just now");
    assert_eq!(last_online_words(0, 5 * minute), "Last online 5 min ago");
    assert_eq!(last_online_words(0, 3 * 60 * minute), "Last online 3 h ago");
    assert_eq!(
        last_online_words(0, 49 * 60 * minute),
        "Last online 2 d ago"
    );
    assert_eq!(crate::profile::body::days_ago(1234), "\u{b7} 1234 days ago");
}
