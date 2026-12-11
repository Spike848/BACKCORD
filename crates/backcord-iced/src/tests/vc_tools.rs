//! The voice channel tools in someone's menu: Follow Me, only where this
//! account may move members, and Anchor, each ticked while chosen and
//! kept in the risky plug-ins' settings.

use backcord_core::application::{Action, Navigation, member_server};

use crate::app::App;
use crate::settings::{ANCHOR_PERSON, FOLLOW_ME_PEOPLE, Risky, SHARE_BAN_PEOPLE, risky_text};

/// Alice, "1", in the server "discord:10" with `roles`; Dave, "4", in
/// its Lounge.
fn server(roles: &[&str]) -> (App, tempfile::TempDir) {
    let (mut app, folder) = super::preview();
    app.client.app = member_server(roles);
    app.client.app.state.preview = true;
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    let _ = app.sync();
    (app, folder)
}

fn turn(app: &mut App, risky: Risky, on: bool) {
    app.layout.prefs.risky_on.insert(risky.key().to_owned(), on);
}

fn rows(app: &App, user: &str) -> Vec<(String, crate::controls::Check)> {
    crate::vc_tools::person_rows(app, user)
        .into_iter()
        .map(|row| (row.label.to_string(), row.check))
        .collect()
}

#[test]
fn follow_me_shows_where_this_account_may_move_members_and_ticks_while_chosen() {
    use crate::controls::Check;

    let (mut app, _folder) = server(&["30"]);
    assert!(rows(&app, "4").is_empty(), "nothing while off");
    turn(&mut app, Risky::FollowMe, true);
    assert_eq!(
        rows(&app, "4"),
        [("Follow Me".to_owned(), Check::Box(false))]
    );
    assert!(rows(&app, "1").is_empty(), "not for this account");
    let _ = crate::vc_tools::menu_act(&mut app, "follow:4", iced::Task::none());
    assert_eq!(risky_text(&app.layout.prefs, FOLLOW_ME_PEOPLE), "4");
    assert_eq!(
        rows(&app, "4"),
        [("Follow Me".to_owned(), Check::Box(true))]
    );
    let _ = crate::vc_tools::menu_act(&mut app, "follow:4", iced::Task::none());
    assert_eq!(risky_text(&app.layout.prefs, FOLLOW_ME_PEOPLE), "");
    turn(&mut app, Risky::FollowMe, false);
    crate::settings::set_risky_text(&mut app, FOLLOW_ME_PEOPLE, String::new());

    // A Crew member may not move members: no Follow Me.
    let (mut app, _folder) = server(&["20"]);
    turn(&mut app, Risky::FollowMe, true);
    assert!(rows(&app, "4").is_empty());
    turn(&mut app, Risky::FollowMe, false);
}

#[test]
fn anchor_is_one_person_chosen_from_their_menu() {
    use crate::controls::Check;

    let (mut app, _folder) = server(&["20"]);
    assert!(rows(&app, "4").is_empty(), "nothing while off");
    turn(&mut app, Risky::Anchor, true);
    assert_eq!(rows(&app, "4"), [("Anchor".to_owned(), Check::Box(false))]);
    let _ = crate::vc_tools::menu_act(&mut app, "anchor:4", iced::Task::none());
    assert_eq!(risky_text(&app.layout.prefs, ANCHOR_PERSON), "4");
    // Anchoring to Cara instead lets go of Dave.
    let _ = crate::vc_tools::menu_act(&mut app, "anchor:3", iced::Task::none());
    assert_eq!(risky_text(&app.layout.prefs, ANCHOR_PERSON), "3");
    assert_eq!(rows(&app, "4"), [("Anchor".to_owned(), Check::Box(false))]);
    assert_eq!(rows(&app, "3"), [("Anchor".to_owned(), Check::Box(true))]);
    let _ = crate::vc_tools::menu_act(&mut app, "anchor:3", iced::Task::none());
    assert_eq!(risky_text(&app.layout.prefs, ANCHOR_PERSON), "");
    turn(&mut app, Risky::Anchor, false);
    crate::settings::set_risky_text(&mut app, ANCHOR_PERSON, String::new());
}

#[test]
fn share_ban_permission_is_ticked_from_their_menu() {
    use crate::controls::Check;

    let (mut app, _folder) = server(&["20"]);
    turn(&mut app, Risky::ShareBan, true);
    assert_eq!(
        rows(&app, "4"),
        [("Share Ban Permission".to_owned(), Check::Box(false))]
    );
    let _ = crate::vc_tools::menu_act(&mut app, "shareban:4", iced::Task::none());
    let _ = crate::vc_tools::menu_act(&mut app, "shareban:6", iced::Task::none());
    assert_eq!(risky_text(&app.layout.prefs, SHARE_BAN_PEOPLE), "4, 6");
    assert_eq!(
        rows(&app, "6"),
        [("Share Ban Permission".to_owned(), Check::Box(true))]
    );
    turn(&mut app, Risky::ShareBan, false);
    crate::settings::set_risky_text(&mut app, SHARE_BAN_PEOPLE, String::new());
}
