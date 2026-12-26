//! The "mp4" plug-ins (settings/pages/call_rules_page.rs): their cards and
//! dialogs keep what's chosen, and what each shows in the window.

use backcord_core::{
    application::{Action, DmScreen, Navigation},
    chat::FriendRequest,
};

use super::{change, interact, preview, shows};
use crate::{
    app::{App, Message},
    settings::{Event, Extra, Section, call_rules_page::CallRules},
};

fn turn_on(app: &mut App, call_rules: CallRules) {
    app.layout
        .prefs
        .mp4_on
        .insert(call_rules.key().to_owned(), true);
}

fn open_plugins(app: &mut App) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    serde_json::from_slice(&std::fs::read(folder.path().join("layout.json")).expect("layout.json"))
        .expect("json")
}

#[test]
fn the_sleep_timers_dialog_keeps_its_minutes() {
    let (mut app, folder) = preview();
    open_plugins(&mut app);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::CallRules(
        CallRules::SleepTimer,
    )))));
    assert!(shows(&app, "LEAVE THE CALL AFTER"));
    interact(&mut app, |ui| {
        ui.click("15 min").expect("the choice");
    });
    assert_eq!(
        crate::settings::call_rules_page::sleep_minutes(&app.layout.prefs),
        15
    );
    assert_eq!(stored(&folder)["mp4_text"]["sleep_minutes"], "15");
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(
        crate::settings::call_rules_page::sleep_minutes(&kept.prefs),
        15,
        "after a restart"
    );
}

#[test]
fn sort_friends_by_date_dates_the_requests_newest_first() {
    let (mut app, _folder) = preview();
    let request = |id: &str, name: &str, since| FriendRequest {
        id: id.into(),
        name: name.into(),
        username: Some(format!("{}_", name.to_lowercase())),
        avatar: None,
        incoming: false,
        spam: false,
        since: Some(since),
    };
    change(&mut app, |state| {
        state.friend_requests = vec![
            request("11", "Max", 1_700_000_000_000),
            request("12", "Ned", 1_750_000_000_000),
        ];
    });
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client
        .dispatch(Action::OpenDmScreen(DmScreen::Requests));
    let _ = app.sync();
    let dated =
        |name: &str, seconds| format!("{name} · {}", backcord_core::clock::profile_day(seconds));
    assert!(shows(&app, "max_"));
    assert!(!shows(&app, &dated("max_", 1_700_000_000)), "off unless on");
    turn_on(&mut app, CallRules::SortFriendsByDate);
    assert!(shows(&app, &dated("max_", 1_700_000_000)));
    assert!(shows(&app, &dated("ned_", 1_750_000_000)));
}
