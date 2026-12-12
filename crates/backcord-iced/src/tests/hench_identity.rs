//! A henchman's Edit Profile keeps a picked avatar to the henchman it was
//! picked for and refuses one too large; Identity forgets its last result
//! however it's closed; the henchmen menu's row closes with the popups.

use backcord_core::henchmen::ProfileEditing;
use backcord_core::identity::IdentityDone;

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    henchman_profile::Event as HenchEvent,
    identity::Event as IdentityEvent,
};

/// `account`'s profile open in Edit Profile, read.
fn editing(app: &mut App, account: &str) {
    change(app, |state| {
        state.henchmen.editing = Some(ProfileEditing {
            account: account.into(),
            name: format!("Hench {account}"),
            loaded: Some(Ok(())),
            ..Default::default()
        });
    });
}

fn hench(app: &mut App, event: HenchEvent) {
    let _ = app.update(Message::HenchProfile(event));
}

fn avatar(app: &App) -> Option<(String, Vec<u8>)> {
    let editing = app.client.state().henchmen.editing.as_ref()?;
    editing.draft.avatar.clone()
}

#[test]
fn a_picked_avatar_lands_only_on_the_henchman_it_was_picked_for() {
    let (mut app, _folder) = preview();
    editing(&mut app, "7");
    // Picked for another henchman, whose profile was closed meanwhile.
    hench(
        &mut app,
        HenchEvent::Avatar("8".into(), "image/png".into(), vec![1, 2, 3]),
    );
    assert_eq!(avatar(&app), None);
    hench(
        &mut app,
        HenchEvent::Avatar("7".into(), "image/png".into(), vec![1, 2, 3]),
    );
    assert_eq!(avatar(&app), Some(("image/png".to_owned(), vec![1, 2, 3])));
}

#[test]
fn a_too_large_avatar_is_refused_with_an_error_in_the_dialog() {
    let refusal = "That picture is over 10 MB: choose a smaller one.";
    let (mut app, _folder) = preview();
    editing(&mut app, "7");
    // Another henchman's refusal doesn't show on this one's.
    hench(&mut app, HenchEvent::AvatarTooBig("8".into()));
    assert!(app.call.hench_avatar_error.is_none());
    hench(&mut app, HenchEvent::AvatarTooBig("7".into()));
    assert!(shows(&app, refusal));
    assert_eq!(avatar(&app), None);
    // A good picture afterwards clears it, and so does closing.
    hench(
        &mut app,
        HenchEvent::Avatar("7".into(), "image/png".into(), vec![1]),
    );
    assert!(!shows(&app, refusal));
    hench(&mut app, HenchEvent::AvatarTooBig("7".into()));
    hench(&mut app, HenchEvent::Close);
    assert!(app.call.hench_avatar_error.is_none());
}

#[test]
fn identity_closed_from_the_title_bar_forgets_its_last_result() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Identity(IdentityEvent::Toggle));
    assert!(app.identity.open);
    change(&mut app, |state| {
        state.identity.last = Some(Ok(IdentityDone {
            username: None,
            display_name: "Somebody".into(),
            notes: vec![],
        }));
    });
    let _ = app.update(Message::Identity(IdentityEvent::Toggle));
    assert!(!app.identity.open);
    assert_eq!(app.client.state().identity.last, None);
}

#[test]
fn closing_the_call_popups_closes_the_henchmen_rows_menu() {
    let (mut app, _folder) = preview();
    app.call.hench_menu = Some("7".into());
    crate::call::popups::close_popup(&mut app);
    assert_eq!(app.call.hench_menu, None);
}
