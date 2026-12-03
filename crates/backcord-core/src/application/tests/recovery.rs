//! Signing in to Discord when it asks for more than a password: the new
//! location, the forgotten password and its links, and the suspended
//! account's review.

use super::*;
use crate::{
    application::{Done, LinkIntent, LinkStep, PasswordKind, Recover, Secret, Suspension},
    chat::{Appeal, Standing, StandingState, Violation},
    discord_link::Progress,
};

fn linking() -> Application {
    let mut app = Application::default();
    app.dispatch(Action::LinkDiscord);
    app
}

#[test]
fn a_new_location_takes_the_emails_link_and_signs_in_again() {
    let mut app = linking();
    app.linking(Progress::Location {
        login: "alice@example.com".into(),
        password: Secret::new("hunter22"),
        phone: None,
        error: None,
        sent: false,
    });
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Location { .. })
    ));
    // Nothing typed, nothing sent.
    assert!(
        app.dispatch(Action::DiscordStep {
            text: "  ".into(),
            password: String::new()
        })
        .is_empty()
    );
    let effects = app.dispatch(Action::DiscordStep {
        text: " https://discord.com/authorize-ip#token=abc ".into(),
        password: String::new(),
    });
    let [
        Effect::LinkDiscordStep(LinkStep::Location {
            login,
            password,
            phone: None,
            text,
        }),
    ] = effects.as_slice()
    else {
        panic!("not the location's step")
    };
    assert_eq!(login, "alice@example.com");
    assert_eq!(password.expose(), "hunter22");
    assert_eq!(text.expose(), "https://discord.com/authorize-ip#token=abc");
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    let Some(Effect::LinkDiscordStep(step)) = effects.first() else {
        unreachable!()
    };
    // No secret reaches a log through the state or the step.
    let shown = format!("{:?} {step:?}", app.state.discord_link);
    assert!(!shown.contains("hunter22") && !shown.contains("abc"));
    // A link Discord refused shows again with what was wrong.
    app.linking(Progress::Location {
        login: "alice@example.com".into(),
        password: Secret::new("hunter22"),
        phone: None,
        error: Some("Invalid verification token.".into()),
        sent: false,
    });
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Location { error: Some(_), .. })
    ));
    // Going on, the login is the sign-in's again.
    assert!(matches!(
        app.linking(Progress::Linked).as_slice(),
        [Effect::Start(chat::Start::Restore)]
    ));
}

#[test]
fn a_phone_login_texts_its_code_again_on_asking() {
    let mut app = linking();
    assert!(app.dispatch(Action::DiscordResend).is_empty(), "no phase");
    app.linking(Progress::Location {
        login: "+393331234567".into(),
        password: Secret::new("hunter22"),
        phone: Some("+393331234567".into()),
        error: Some("Invalid verification code.".into()),
        sent: false,
    });
    let effects = app.dispatch(Action::DiscordResend);
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::ResendCode { phone })] if phone == "+393331234567"
    ));
    // The old error goes while the new code is on its way, and the phase says so.
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Location {
            error: None,
            sent: false,
            ..
        })
    ));
    app.linking(Progress::Resent(None));
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Location { sent: true, .. })
    ));
    app.linking(Progress::Resent(Some("Rate limited.".into())));
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Location {
            sent: false,
            error: Some(_),
            ..
        })
    ));
}

#[test]
fn a_forgotten_password_goes_from_the_email_to_the_new_password() {
    let mut app = Application::default();
    app.dispatch(Action::OpenDiscordRecover(true));
    assert_eq!(
        app.state.discord_link,
        Some(DiscordLink::Recover(Recover::Forgot { error: None }))
    );
    let effects = app.dispatch(Action::DiscordStep {
        text: " alice@example.com ".into(),
        password: String::new(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::Forgot { login })] if login == "alice@example.com"
    ));
    app.linking(Progress::Recover(Recover::Link {
        intent: LinkIntent::Reset,
        phone: None,
        error: None,
        sent: false,
    }));
    let effects = app.dispatch(Action::DiscordStep {
        text: "https://discord.com/reset#token=t".into(),
        password: String::new(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::Link {
            intent: LinkIntent::Reset,
            phone: None,
            ..
        })]
    ));
    app.linking(Progress::Recover(Recover::NewPassword {
        kind: PasswordKind::Reset,
        token: Secret::new("t"),
        error: None,
    }));
    // A password Discord would refuse is refused here, staying on the phase.
    assert!(
        app.dispatch(Action::DiscordStep {
            text: String::new(),
            password: "short".into()
        })
        .is_empty()
    );
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Recover(Recover::NewPassword {
            error: Some(_),
            ..
        }))
    ));
    let effects = app.dispatch(Action::DiscordStep {
        text: String::new(),
        password: "a new password".into(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::NewPassword {
            kind: PasswordKind::Reset,
            ..
        })]
    ));
    let Some(Effect::LinkDiscordStep(step)) = effects.first() else {
        unreachable!()
    };
    assert!(!format!("{step:?}").contains("a new password"));
}

#[test]
fn the_link_screen_opens_without_a_login_and_not_while_linked() {
    let mut app = Application::default();
    app.dispatch(Action::OpenDiscordRecover(false));
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Recover(Recover::Link {
            intent: LinkIntent::Any,
            ..
        }))
    ));
    app.linking(Progress::Recover(Recover::Done(Done::Reverted(
        "alice@example.com".into(),
    ))));
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Recover(Recover::Done(_)))
    ));
    app.dispatch(Action::CancelDiscordLink);
    assert_eq!(app.state.discord_link, None);
    app.state.discord_linked = true;
    assert!(app.dispatch(Action::OpenDiscordRecover(true)).is_empty());
    assert_eq!(app.state.discord_link, None);
}

#[test]
fn a_suspended_account_asks_a_review_of_a_violation() {
    let mut app = linking();
    let violation = Violation {
        id: "9".into(),
        description: "Spam".into(),
        server: None,
        explainer: None,
        actions: vec!["Account suspended".into()],
        at: None,
        expires: None,
        appeal: Appeal::InApp,
    };
    app.linking(Progress::Suspended(Suspension {
        token: Secret::new("suspended-token"),
        standing: Some(Standing {
            state: StandingState::Suspended,
            violations: vec![violation],
        }),
        notice: None,
        error: None,
    }));
    // A signal out of range, or a note too long, goes nowhere.
    assert!(
        app.dispatch(Action::DiscordReview {
            violation: "9".into(),
            signal: 4,
            note: String::new()
        })
        .is_empty()
    );
    assert!(
        app.dispatch(Action::DiscordReview {
            violation: "9".into(),
            signal: 1,
            note: "n".repeat(1001)
        })
        .is_empty()
    );
    let effects = app.dispatch(Action::DiscordReview {
        violation: "9".into(),
        signal: 2,
        note: " It was one message. ".into(),
    });
    let [
        Effect::LinkDiscordStep(LinkStep::Review {
            token,
            violation,
            signal: 2,
            note,
        }),
    ] = effects.as_slice()
    else {
        panic!("not the review's step")
    };
    assert_eq!(token.expose(), "suspended-token");
    assert_eq!(
        (violation.as_str(), note.as_str()),
        ("9", "It was one message.")
    );
    assert!(!format!("{:?}", app.state.discord_link).contains("suspended-token"));
    // It stays on the suspension, which a request's outcome refreshes.
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Suspended(_))
    ));
}
