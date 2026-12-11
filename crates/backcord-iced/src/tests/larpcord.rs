//! LarpCord: the pencil by the Inbox opens its panel; what's saved shows on
//! your own account where it's drawn, and Reset brings back the real one;
//! Stream Proof shows the real profile but for the email and phone; and a
//! person's menu imports their name and bio, saves them, and takes the
//! import away again.

use std::sync::Arc;

use backcord_core::{application::ProfileView, chat::Profile};
use iced::Task;

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    larpcord::{self, Event, Field},
    window_bar,
};

const ME: &str = "880000000000000001";
const THEM: &str = "880000000000000002";

/// Signed in to Discord as `ME`, called Real Me.
fn signed_in(app: &mut App) {
    change(app, |state| {
        state.discord_user = Some(ME.into());
        state.account_name = Some("Real Me".into());
    });
}

/// The panel opened on `ME`, the display name, bio, email and phone
/// written, and saved.
fn larp_saved(app: &mut App) {
    let _ = larpcord::update(app, Event::Open);
    assert_eq!(app.larpcord.account, ME);
    for (field, value) in [
        (Field::DisplayName, "Larp Lord"),
        (Field::Bio, "not really me"),
        (Field::Email, "larp@example.com"),
        (Field::Phone, "+1 555 0100"),
    ] {
        let _ = larpcord::update(app, Event::Text(field, value.into()));
    }
    let _ = larpcord::update(app, Event::Save);
}

#[test]
fn the_pencil_sits_by_the_inbox_and_opens_the_panel() {
    let (mut app, _folder) = preview();
    app.shell.own_title_bar = true;
    window_bar::fit_window(&mut app);
    let tips: Vec<&str> = window_bar::bar_tools(&app)
        .iter()
        .map(|tool| tool.1)
        .collect();
    let pencil = tips
        .iter()
        .position(|tip| *tip == "LarpCord")
        .expect("the pencil");
    assert_eq!(tips.get(pencil + 1), Some(&"Inbox"), "{tips:?}");
    assert!(!shows(&app, "Simulate Nitro"));
    let _ = app.update(Message::Bar(window_bar::Event::LarpCord));
    assert!(app.larpcord.open);
    assert!(shows(&app, "LarpCord"));
    assert!(shows(&app, "Simulate Nitro"));
    assert!(shows(&app, "Client-side"));
    let _ = app.update(Message::Bar(window_bar::Event::LarpCord));
    assert!(!app.larpcord.open, "the pencil again closes it");
    // Its settings take the pencil away, and turning it off too.
    app.layout.prefs.larpcord_button = Some(false);
    assert!(
        !window_bar::bar_tools(&app)
            .iter()
            .any(|tool| tool.1 == "LarpCord")
    );
    app.layout.prefs.larpcord_button = None;
    app.layout.prefs.larpcord = Some(false);
    assert!(
        !window_bar::bar_tools(&app)
            .iter()
            .any(|tool| tool.1 == "LarpCord")
    );
}

#[test]
fn saved_it_shows_on_your_account_and_reset_brings_back_the_real_one() {
    let (mut app, _folder) = preview();
    signed_in(&mut app);
    assert!(shows(&app, "Real Me"));
    larp_saved(&mut app);
    assert!(!app.larpcord.open, "Save closes the panel");
    assert!(app.layout.prefs.larpcord_profiles[ME].on);
    assert!(shows(&app, "Larp Lord"), "the account panel");
    assert!(!shows(&app, "Real Me"));
    // Your own profile, wherever it opens.
    let view = Arc::new(ProfileView {
        profile: Profile {
            id: ME.into(),
            name: "Real Me".into(),
            bio: "the real bio".into(),
            ..Profile::default()
        },
        ..ProfileView::default()
    });
    let dressed = larpcord::dressed(&view).expect("your own profile dressed");
    assert_eq!(dressed.profile.name, "Larp Lord");
    assert_eq!(dressed.profile.bio, "not really me");
    let theirs = Arc::new(ProfileView {
        profile: Profile {
            id: THEM.into(),
            ..Profile::default()
        },
        ..ProfileView::default()
    });
    assert!(larpcord::dressed(&theirs).is_none(), "nobody else's");
    // Reset forgets it and turns it off.
    let _ = larpcord::update(&mut app, Event::Open);
    assert_eq!(
        app.larpcord.draft.display_name, "Larp Lord",
        "what was saved"
    );
    let _ = larpcord::update(&mut app, Event::Reset);
    assert!(!app.layout.prefs.larpcord_profiles.contains_key(ME));
    assert!(app.larpcord.draft.display_name.is_empty());
    let _ = larpcord::update(&mut app, Event::Close);
    assert!(shows(&app, "Real Me"));
    assert!(!shows(&app, "Larp Lord"));
    assert!(larpcord::dressed(&view).is_none());
}

#[test]
fn stream_proof_shows_the_real_profile_but_keeps_the_email_and_phone() {
    let (mut app, _folder) = preview();
    signed_in(&mut app);
    larp_saved(&mut app);
    assert!(shows(&app, "Larp Lord"));
    let _ = app.stream_proof_event(crate::stream_proof::Event::Toggle);
    assert!(app.stream_proof.active);
    let _ = app.sync();
    assert!(shows(&app, "Real Me"), "the real name on stream");
    assert!(larpcord::active(ME).is_none());
    assert_eq!(
        larpcord::contact(ME),
        (
            Some("larp@example.com".to_owned()),
            Some("+1 555 0100".to_owned())
        ),
        "the stand-ins stay, so the real ones never show"
    );
    let _ = app.stream_proof_event(crate::stream_proof::Event::Toggle);
    let _ = app.sync();
    assert!(shows(&app, "Larp Lord"));
}

#[test]
fn a_persons_menu_imports_their_name_and_bio() {
    let (mut app, _folder) = preview();
    signed_in(&mut app);
    // Their profile, as BACKCORD fetched it when it opened.
    change(&mut app, |state| {
        state.profile = Some(Arc::new(ProfileView {
            profile: Profile {
                id: THEM.into(),
                name: "Sam Other".into(),
                handle: "sam".into(),
                bio: "sam's own bio".into(),
                ..Profile::default()
            },
            ..ProfileView::default()
        }));
    });
    let labels = |app: &App, user: &str| -> Vec<String> {
        larpcord::person_rows(app, user)
            .iter()
            .map(|row| row.label.to_string())
            .collect()
    };
    assert_eq!(
        labels(&app, THEM),
        ["Import Profile into LarpCord", "Save Profile"]
    );
    assert!(labels(&app, ME).is_empty(), "not on your own");
    let _ = larpcord::menu_act(&mut app, &format!("import|{THEM}"), Task::none());
    let mine = &app.layout.prefs.larpcord_profiles[ME];
    assert!(mine.on);
    assert_eq!(
        (
            mine.display_name.as_str(),
            mine.username.as_str(),
            mine.bio.as_str()
        ),
        ("Sam Other", "sam", "sam's own bio")
    );
    assert_eq!(mine.imported_from, THEM);
    assert_eq!(app.account.name, "Sam Other", "the account panel");
    assert_eq!(
        labels(&app, THEM).last().map(String::as_str),
        Some("Remove LarpCord Import")
    );
    let _ = larpcord::menu_act(&mut app, &format!("remove|{THEM}"), Task::none());
    assert!(!app.layout.prefs.larpcord_profiles.contains_key(ME));
    assert_eq!(app.account.name, "Real Me");
    // Save Profile keeps it among the saved, for the panel to load.
    let _ = larpcord::menu_act(&mut app, &format!("save|{THEM}"), Task::none());
    assert_eq!(app.layout.prefs.larpcord_saved[0].name, "Sam Other");
    assert!(!app.layout.prefs.larpcord_profiles.contains_key(ME));
    let _ = larpcord::update(&mut app, Event::Open);
    let _ = larpcord::update(&mut app, Event::Saved(0));
    assert_eq!(app.larpcord.draft.bio, "sam's own bio");
}

#[test]
fn context_larp_jokes_show_a_notice_and_send_nothing() {
    let (mut app, _folder) = preview();
    signed_in(&mut app);
    assert!(larpcord::joke_rows(&app, THEM).is_empty(), "off by default");
    app.layout.prefs.context_larp = Some(true);
    let labels: Vec<String> = larpcord::joke_rows(&app, THEM)
        .iter()
        .map(|row| row.label.to_string())
        .collect();
    assert_eq!(
        labels,
        [
            "Kill User",
            "Crucify User",
            "Skin User Alive",
            "Doxx User",
            "Rape User",
            "Impregnate User",
            "Fuck User",
            "Inform Israel of User",
            "Exterminate User"
        ]
    );
    assert!(larpcord::joke_rows(&app, "").is_empty());
    app.client.sent.clear();
    let key = format!("joke:skin|{THEM}");
    let _ = larpcord::menu_act(&mut app, &key, Task::none());
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some(format!("Skinned <@{THEM}> alive").as_str())
    );
    assert!(app.client.sent.is_empty(), "nothing goes to Discord");
}
