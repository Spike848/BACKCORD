//! The badge directory a profile's badge opens: the badge clicked chosen,
//! with its name, dates, how it's unlocked and its tiers; another badge
//! chosen in its list; View Your Badges and back; Escape and its X.

use backcord_core::{
    application::ProfileView,
    chat::{DirectoryBadge, DirectoryTier, Profile, ProfileBadge},
};
use iced::{keyboard, keyboard::key};

use super::{change, interact, preview, shows};
use crate::{app::Message, badge_directory::Event};

fn profile_badge(id: &str, description: &str, hash: &str) -> ProfileBadge {
    ProfileBadge {
        id: id.into(),
        description: description.into(),
        icon: format!("https://cdn.discordapp.com/badge-icons/{hash}.png"),
        link: None,
        level: None,
        level_icon: None,
    }
}

fn tier(key: &str, name: &str, milestone: &str, owned: bool) -> DirectoryTier {
    DirectoryTier {
        key: key.into(),
        name: name.into(),
        icon: Some(format!("https://cdn.discordapp.com/badge-icons/{key}.png")),
        milestone: milestone.into(),
        owned,
    }
}

fn nitro() -> DirectoryBadge {
    DirectoryBadge {
        name: "Nitro".into(),
        description: "Subscribe to Nitro to unlock this badge.".into(),
        info: "Subscriber since 11/19/26".into(),
        unlocked_ms: Some(1_795_082_400_000),
        icon: Some("https://cdn.discordapp.com/badge-icons/starter.png".into()),
        owned: true,
        current_tier: Some("starter".into()),
        tiers: vec![
            tier("starter", "Starter", "", true),
            tier("bronze", "Bronze", "1 month", false),
            tier("silver", "Silver", "3 months", false),
            tier("gold", "Gold", "6 months", false),
            tier("opal", "Opal", "6+ years", false),
        ],
        ..Default::default()
    }
}

fn escape(app: &mut crate::app::App) {
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
}

#[test]
fn a_clicked_badge_shows_discords_card_with_its_tiers_and_your_own() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_user = Some("1".into());
        state.profile = Some(std::sync::Arc::new(ProfileView {
            profile: Profile {
                id: "7".into(),
                name: "Saky".into(),
                handle: "saky".into(),
                badges: vec![
                    profile_badge("premium", "Subscriber since Nov 19, 2026", "starter"),
                    profile_badge("hypesquad_house_1", "HypeSquad Bravery", "brave"),
                ],
                ..Default::default()
            },
            ..Default::default()
        }));
    });
    // The second badge clicked; until Discord answers, the profile's show.
    let _ = app.update(Message::Badges(Event::Open {
        user: "7".into(),
        at: 1,
    }));
    let directory = app.client.state().badges.as_ref().expect("the directory");
    assert_eq!((directory.name.as_str(), directory.selected), ("Saky", 1));
    for words in [
        "Saky's badges",
        "Explore their badges, or view your badges to find out what you can unlock next.",
        "HYPESQUAD BRAVERY",
        "View Your Badges",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // Discord's answer: the Nitro badge chosen as clicked first, with its
    // dates, Get Nitro and every tier, a lock on those not reached.
    let _ = app.update(Message::Badges(Event::Close));
    assert!(app.client.state().badges.is_none());
    let _ = app.update(Message::Badges(Event::Open {
        user: "7".into(),
        at: 0,
    }));
    let bravery = DirectoryBadge {
        name: "HypeSquad Bravery".into(),
        description: "Join a HypeSquad house to unlock this badge.".into(),
        icon: Some("https://cdn.discordapp.com/badge-icons/brave.png".into()),
        owned: true,
        ..Default::default()
    };
    answer(&mut app, Some("7"), vec![bravery, nitro()]);
    assert_eq!(
        app.client.state().badges.as_ref().unwrap().selected,
        1,
        "the badge clicked, found by its picture in Discord's list"
    );
    for words in [
        "NITRO STARTER",
        "Subscribe to Nitro to unlock this badge.",
        // No Nitro Upsell, on until turned off, leaves out Get Nitro.
        "Saky's Progress",
        "Starter",
        "Bronze",
        "1 month",
        "Opal",
        "6+ years",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(
        present_dates(&app),
        "what it says of them, then when it was unlocked"
    );
    // Another badge chosen in the list.
    let _ = app.update(Message::Badges(Event::Pick(0)));
    assert!(shows(&app, "HYPESQUAD BRAVERY"));
    assert!(shows(&app, "Join a HypeSquad house to unlock this badge."));
    assert!(!shows(&app, "Saky's Progress"), "no tiers");
    assert!(!shows(&app, "Get Nitro"));
    // View Your Badges: this account's, those owned, then those it can unlock.
    interact(&mut app, |ui| {
        ui.click("View Your Badges").expect("View Your Badges");
    });
    assert!(app.client.state().badges.as_ref().unwrap().own);
    assert!(shows(&app, "Your badges"));
    assert!(shows(&app, "Loading..."), "until Discord answers");
    let quest = DirectoryBadge {
        name: "Quest".into(),
        ..Default::default()
    };
    answer(&mut app, None, vec![quest, nitro()]);
    for words in [
        "Browse your badges and discover new ones you can unlock.",
        "Available to unlock",
        "Your progress",
        "Saky's Badges",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let _ = app.update(Message::Badges(Event::Pick(1)));
    assert!(shows(&app, "Not unlocked yet"));
    // And back to theirs, at the badge clicked.
    interact(&mut app, |ui| {
        ui.click("Saky's Badges").expect("back to theirs");
    });
    assert!(shows(&app, "NITRO STARTER"));
    escape(&mut app);
    assert!(app.client.state().badges.is_none(), "Escape closes it");
}

/// Discord's answer for someone's badges, or this account's with none.
fn answer(app: &mut crate::app::App, user: Option<&str>, badges: Vec<DirectoryBadge>) {
    let _ = app.client.app.apply(backcord_core::chat::Event::Badges {
        user: user.map(str::to_owned),
        result: Ok(badges),
    });
    change(app, |_| {});
}

/// The dates line: what the badge says of its owner, a bullet, then when
/// it was unlocked, in the date format chosen.
fn present_dates(app: &crate::app::App) -> bool {
    let badge = nitro();
    let line = crate::badge_directory::dates(&badge);
    line.starts_with("Subscriber since 11/19/26 • Unlocked ") && shows(app, &line)
}
