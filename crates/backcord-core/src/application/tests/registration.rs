//! Making a Discord account from the register form.

use super::*;
use crate::{application::NewAccount, discord_link::Progress};

fn account() -> NewAccount {
    NewAccount {
        email: "new@example.com".into(),
        display_name: "Nuova Persona".into(),
        username: "someone_new".into(),
        password: Secret::new("a-long-password"),
        day: "17".into(),
        month: "5".into(),
        year: "1990".into(),
        consent: true,
    }
}

#[test]
fn the_date_of_birth_is_a_day_of_the_calendar() {
    let mut form = account();
    assert_eq!(form.date_of_birth().as_deref(), Some("1990-05-17"));
    for (day, month, year) in [
        ("31", "4", "1990"),
        ("29", "2", "1990"),
        ("1", "13", "1990"),
    ] {
        (form.day, form.month, form.year) = (day.into(), month.into(), year.into());
        assert_eq!(form.date_of_birth(), None, "{day}/{month}/{year}");
    }
    (form.day, form.month, form.year) = ("29".into(), "2".into(), "2000".into());
    assert_eq!(form.date_of_birth().as_deref(), Some("2000-02-29"));
}

/// The username's check, the form going once and only complete, Discord's
/// mistakes under their fields, its captcha in the web view or the
/// browser, and the new account linked.
#[test]
fn a_register_form_goes_complete_shows_discords_mistakes_and_links_the_account() {
    let mut app = Application::default();
    app.state.busy = false;
    // The username typed is asked about; the same name again isn't.
    assert!(matches!(
        app.dispatch(Action::CheckUsername("taken ".into())).as_slice(),
        [Effect::CheckUsername(name)] if name == "taken"
    ));
    assert!(
        app.dispatch(Action::CheckUsername("taken".into()))
            .is_empty()
    );
    app.linking(Progress::Username {
        name: "taken".into(),
        free: Some(false),
    });
    assert_eq!(
        app.state.registration.username,
        Some(UsernameCheck {
            name: "taken".into(),
            free: Some(false),
        })
    );
    // An answer about a name no longer typed is let go.
    app.dispatch(Action::CheckUsername("someone_new".into()));
    app.linking(Progress::Username {
        name: "taken".into(),
        free: Some(false),
    });
    assert_eq!(app.state.registration.username.as_ref().unwrap().free, None);

    // Without the terms agreed to, or without a date, nothing goes.
    let mut unticked = account();
    unticked.consent = false;
    assert!(app.dispatch(Action::RegisterDiscord(unticked)).is_empty());
    let mut undated = account();
    undated.day = "31".into();
    undated.month = "2".into();
    assert!(app.dispatch(Action::RegisterDiscord(undated)).is_empty());

    // The form goes once.
    assert!(matches!(
        app.dispatch(Action::RegisterDiscord(account())).as_slice(),
        [Effect::RegisterDiscord(sent)] if sent == &account()
    ));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    assert!(app.dispatch(Action::RegisterDiscord(account())).is_empty());
    assert!(
        app.dispatch(Action::CheckUsername("other".into()))
            .is_empty()
    );

    // Discord's mistakes go under their fields, and the form shows again.
    app.linking(Progress::Refused(vec![
        ("email".into(), "Email is already registered.".into()),
        ("invite".into(), "Unknown invite.".into()),
    ]));
    assert_eq!(app.state.discord_link, None);
    assert_eq!(
        app.state.registration.error("email"),
        Some("Email is already registered.")
    );
    assert_eq!(
        app.state.registration.other_errors().collect::<Vec<_>>(),
        ["Unknown invite."]
    );

    // Sent again, the old mistakes go; the captcha opens; the account links.
    app.dispatch(Action::RegisterDiscord(account()));
    assert!(app.state.registration.errors.is_empty());
    let page = "http://127.0.0.1:9/captcha/1".to_owned();
    assert!(matches!(
        app.linking(Progress::Captcha(page.clone())).as_slice(),
        [Effect::OpenPage(opened)] if *opened == page
    ));
    app.linking(Progress::Linked);
    assert!(app.state.discord_linked);
    assert!(app.dispatch(Action::RegisterDiscord(account())).is_empty());
}
