//! Signing in to Discord when it asks for more than a password: the new
//! location, the forgotten password and its links, and the suspended
//! account's review.

use super::*;
use crate::{
    application::{
        Done, LinkIntent, LinkStep, PasswordKind, Recover, ResetMfa, Secret, Suspension,
    },
    chat::{Appeal, MfaMethod, Standing, StandingState, Violation},
    discord_link::Progress,
};

/// The sign-in form's linking under way, as Log In starts it.
fn linking() -> Application {
    let mut app = Application::default();
    app.state.discord_link = Some(DiscordLink::Checking);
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
fn a_reset_with_two_factor_authentication_asks_for_each_methods_code() {
    let mut app = linking();
    let asked = ResetMfa::new(
        Secret::new("reset-token"),
        Secret::new("a new password"),
        Secret::new("reset-ticket"),
        vec![
            MfaMethod::Passkey,
            MfaMethod::App,
            MfaMethod::Sms,
            MfaMethod::Backup,
        ],
        None,
    );
    assert_eq!(
        asked.method,
        Some(MfaMethod::App),
        "the first BACKCORD can use"
    );
    let show = |app: &mut Application, mfa: &ResetMfa| {
        app.linking(Progress::Recover(Recover::Mfa(mfa.clone())));
    };
    let mfa = |app: &Application| match &app.state.discord_link {
        Some(DiscordLink::Recover(Recover::Mfa(mfa))) => mfa.clone(),
        other => panic!("not the two-factor step: {other:?}"),
    };
    let step = |app: &mut Application, text: &str| {
        app.dispatch(Action::DiscordStep {
            text: text.into(),
            password: String::new(),
        })
    };
    show(&mut app, &asked);
    // Nothing typed, nothing sent.
    assert!(step(&mut app, "  ").is_empty());
    // The authenticator's code goes with the token, password and ticket.
    let effects = step(&mut app, " 123 456 ");
    let [Effect::LinkDiscordStep(LinkStep::ResetMfa { mfa: sent, code })] = effects.as_slice()
    else {
        panic!("not the reset's code")
    };
    assert_eq!(code.expose(), "123456");
    assert_eq!(
        (
            sent.token.expose(),
            sent.password.expose(),
            sent.ticket.expose()
        ),
        ("reset-token", "a new password", "reset-ticket")
    );
    assert_eq!(sent.method, Some(MfaMethod::App));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    // No secret reaches a log through the step or the state.
    let shown = format!("{sent:?} {code:?} {asked:?}");
    for secret in ["reset-token", "a new password", "reset-ticket", "123456"] {
        assert!(!shown.contains(secret), "{secret} shows");
    }
    // A code Discord refused shows again with its error.
    show(
        &mut app,
        &ResetMfa {
            error: Some("Invalid two-factor code".into()),
            ..asked.clone()
        },
    );
    assert_eq!(mfa(&app).error.as_deref(), Some("Invalid two-factor code"));

    // A texted code is asked for as it's chosen, and can be asked again.
    let effects = app.dispatch(Action::ResetMfaMethod(MfaMethod::Sms));
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::ResetSms { ticket })] if ticket.expose() == "reset-ticket"
    ));
    assert_eq!(mfa(&app).error, None, "the old error goes");
    app.linking(Progress::ResetTexted(Ok("+*******4567".into())));
    assert_eq!(mfa(&app).phone.as_deref(), Some("+*******4567"));
    assert!(matches!(
        app.dispatch(Action::DiscordResend).as_slice(),
        [Effect::LinkDiscordStep(LinkStep::ResetSms { .. })]
    ));
    assert_eq!(mfa(&app).phone, None, "a new code is on its way");
    app.linking(Progress::ResetTexted(Err(
        "Discord asks BACKCORD to slow down.".into(),
    )));
    assert!(mfa(&app).error.is_some());
    app.linking(Progress::ResetTexted(Ok("+*******4567".into())));
    let effects = step(&mut app, "135790");
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::ResetMfa { mfa, code })]
            if mfa.method == Some(MfaMethod::Sms) && code.expose() == "135790"
    ));

    // A backup code, without its dashes; none is texted for it.
    show(&mut app, &asked);
    assert!(
        app.dispatch(Action::ResetMfaMethod(MfaMethod::Backup))
            .is_empty()
    );
    assert!(app.dispatch(Action::DiscordResend).is_empty(), "no text");
    let effects = step(&mut app, "1234-5678");
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::ResetMfa { mfa, code })]
            if mfa.method == Some(MfaMethod::Backup) && code.expose() == "12345678"
    ));

    // "Verify with something else" lists them; a passkey sends nothing, and
    // a method Discord didn't offer isn't taken.
    show(&mut app, &asked);
    app.dispatch(Action::ResetMfaMethods);
    assert_eq!(mfa(&app).method, None);
    assert!(step(&mut app, "123456").is_empty());
    app.dispatch(Action::ResetMfaMethod(MfaMethod::Passkey));
    assert_eq!(mfa(&app).method, Some(MfaMethod::Passkey));
    assert!(step(&mut app, "123456").is_empty());
    app.dispatch(Action::ResetMfaMethod(MfaMethod::Password));
    assert_eq!(mfa(&app).method, Some(MfaMethod::Passkey));
    // With Discord's passkey request, the step goes with no code: Windows
    // asks for the passkey then.
    show(
        &mut app,
        &ResetMfa {
            method: Some(MfaMethod::Passkey),
            passkey: Some(r#"{"publicKey":{"challenge":"ZmFrZQ"}}"#.into()),
            ..asked.clone()
        },
    );
    assert!(matches!(
        step(&mut app, "").as_slice(),
        [Effect::LinkDiscordStep(LinkStep::ResetMfa { mfa, code })]
            if mfa.method == Some(MfaMethod::Passkey) && code.expose().is_empty()
    ));
    // Only a passkey: the list shows, with nothing to type.
    let only = ResetMfa::new(
        Secret::new("t"),
        Secret::new("p"),
        Secret::new("k"),
        vec![MfaMethod::Passkey],
        Some("{}".into()),
    );
    assert_eq!(
        only.method,
        crate::chat::PASSKEYS.then_some(MfaMethod::Passkey),
        "a passkey where Windows can ask for it"
    );
    // Signed in, the login goes on as any other.
    show(&mut app, &asked);
    assert!(matches!(
        app.linking(Progress::Linked).as_slice(),
        [Effect::Start(chat::Start::Restore)]
    ));
}

#[test]
fn a_handed_links_screen_sends_it_only_once_gone_on() {
    let link = "https://discord.com/reset#token=t";
    assert!(crate::discord::discord_email_link(link));
    assert_eq!(crate::discord::discord_link(link).as_deref(), Some(link));
    assert!(!crate::discord::discord_email_link(
        "https://example.com/reset#token=t"
    ));
    // The links that act at once say what they do; a reset asks for the
    // new password first.
    let does = crate::discord::email_link_does;
    assert_eq!(does(link), None);
    assert!(
        does("https://discord.com/login/one-time#token=t")
            .is_some_and(|words| words.contains("logs BACKCORD in"))
    );
    assert!(does("discord://-/authorize-ip#token=t").is_some());
    assert!(does("https://discord.com/report-review#token=t").is_some());
    // The screen opens with nothing sent; Continue sends the link.
    let mut app = Application::default();
    assert!(app.dispatch(Action::OpenDiscordRecover(false)).is_empty());
    let effects = app.dispatch(Action::DiscordStep {
        text: link.into(),
        password: String::new(),
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::LinkDiscordStep(LinkStep::Link {
            intent: LinkIntent::Any,
            phone: None,
            text,
        })] if text.expose() == link
    ));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    // Its token comes back as the new password's screen.
    app.linking(Progress::Recover(Recover::NewPassword {
        kind: PasswordKind::Reset,
        token: Secret::new("t"),
        error: None,
    }));
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Recover(Recover::NewPassword { .. }))
    ));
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

#[test]
fn a_passkey_signs_in_on_the_two_factor_step_or_with_no_password() {
    // On the sign-in form, a passkey alone.
    let mut app = Application::default();
    assert!(matches!(
        app.dispatch(Action::LinkDiscordPasskey).as_slice(),
        [Effect::LinkDiscordPasskey]
    ));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    // Discord wants a second factor: the code, or the account's passkey.
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: Some("options".into()),
        error: None,
        sms: false,
        texted: None,
        totp: true,
        instance: None,
    });
    assert!(matches!(
        app.dispatch(Action::LinkDiscordMfa("123456".into())).as_slice(),
        [Effect::LinkDiscordMfa { ticket, passkey: Some(_), code: Some(code), sms: false, texted: None, .. }]
            if ticket == "login-ticket" && code == "123456"
    ));
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: Some("options".into()),
        error: Some("No passkey was used".into()),
        sms: false,
        texted: None,
        totp: true,
        instance: None,
    });
    assert!(matches!(
        app.dispatch(Action::LinkDiscordPasskey).as_slice(),
        [Effect::LinkDiscordMfa { ticket, passkey: Some(passkey), code: None, .. }]
            if ticket == "login-ticket" && passkey == "options"
    ));
    // Without a passkey on the account, there's none to use.
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: None,
        sms: false,
        texted: None,
        totp: true,
        instance: None,
    });
    assert!(app.dispatch(Action::LinkDiscordPasskey).is_empty());
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Mfa { .. })
    ));
}

/// An account that takes texted codes gets one on the two-factor step, as
/// Discord's "Receive auth code via SMS" sends it; the code typed then goes
/// as the texted one, and a refused one leaves the step on it.
#[test]
fn the_two_factor_step_can_text_the_code() {
    let mut app = Application::default();
    app.dispatch(Action::LinkDiscordPasskey);
    // Without texted codes on the account, there's none to ask for.
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: None,
        sms: false,
        texted: None,
        totp: true,
        instance: None,
    });
    assert!(app.dispatch(Action::LinkDiscordMfaSms).is_empty());
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: None,
        sms: true,
        texted: None,
        totp: true,
        instance: None,
    });
    assert!(matches!(
        app.dispatch(Action::LinkDiscordMfaSms).as_slice(),
        [Effect::LinkDiscordMfaSms { ticket, passkey: None, .. }] if ticket == "login-ticket"
    ));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: None,
        sms: true,
        texted: Some("+*******4567".into()),
        totp: true,
        instance: None,
    });
    assert!(matches!(
        app.dispatch(Action::LinkDiscordMfa("135790".into())).as_slice(),
        [Effect::LinkDiscordMfa { code: Some(code), sms: true, texted: Some(phone), .. }]
            if code == "135790" && phone == "+*******4567"
    ));
    // Back to the app's or a backup code, after a text: that code is taken.
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: Some("Invalid two-factor code".into()),
        sms: true,
        texted: Some("+*******4567".into()),
        totp: true,
        instance: Some("instance-1".into()),
    });
    assert!(app.dispatch(Action::LinkDiscordMfaApp).is_empty());
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Mfa {
            texted: None,
            error: None,
            ..
        })
    ));
    assert!(matches!(
        app.dispatch(Action::LinkDiscordMfa("abcd-1234".into())).as_slice(),
        [Effect::LinkDiscordMfa { sms: true, texted: None, totp: true, instance: Some(instance), .. }]
            if instance == "instance-1"
    ));
    // An empty code says the field is required, without asking Discord.
    app.linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: None,
        sms: false,
        texted: None,
        totp: true,
        instance: None,
    });
    assert!(app.dispatch(Action::LinkDiscordMfa("  ".into())).is_empty());
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Mfa { error: Some(error), .. }) if error == crate::application::FIELD_REQUIRED
    ));
}

/// A sign-in Discord holds back for an account its owner disabled, or
/// scheduled for deletion, offers "Restore Account": the same login and
/// password again, with `undelete`.
#[test]
fn a_disabled_account_is_restored_by_signing_in_again() {
    let mut app = Application::default();
    assert!(matches!(
        app.dispatch(Action::LinkDiscordPassword {
            login: "deleted@example.com".into(),
            password: "password".into(),
        })
        .as_slice(),
        [Effect::LinkDiscordPassword {
            undelete: false,
            ..
        }]
    ));
    // Nothing to restore before Discord says so.
    assert!(app.dispatch(Action::RestoreDiscordAccount).is_empty());
    app.linking(Progress::Disabled {
        login: "deleted@example.com".into(),
        password: Secret::new("password"),
        scheduled: true,
    });
    assert!(matches!(
        app.state.discord_link,
        Some(DiscordLink::Disabled {
            scheduled: true,
            ..
        })
    ));
    assert!(matches!(
        app.dispatch(Action::RestoreDiscordAccount).as_slice(),
        [Effect::LinkDiscordPassword { login, password, undelete: true }]
            if login == "deleted@example.com" && password == "password"
    ));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
}

/// A sign-in whose password Discord wants changed asks for it once in,
/// and not after one that failed.
#[test]
fn a_password_to_change_is_asked_for_once_signed_in() {
    let mut app = linking();
    app.linking(Progress::PasswordOutdated);
    assert_eq!(
        app.required_action(),
        Some(crate::application::REQUIRED_PASSWORD)
    );
    app.linking(Progress::Failed("Discord didn't accept that token.".into()));
    assert_eq!(app.required_action(), None);
    let mut app = linking();
    app.linking(Progress::PasswordOutdated);
    app.linking(Progress::Linked);
    assert_eq!(
        app.required_action(),
        Some(crate::application::REQUIRED_PASSWORD)
    );
}

/// A login location confirmed by opening the email's link on the phone, or
/// in a browser, needs no link pasted: "Log In again" on its screen signs in
/// again with the login and password, and Discord's next word (a new
/// location again, with why) replaces the screen.
#[test]
#[cfg(feature = "discord")]
fn a_location_confirmed_elsewhere_signs_in_again_from_its_screen() {
    let mut app = linking();
    app.linking(Progress::Location {
        login: "alice@example.com".into(),
        password: Secret::new("hunter22"),
        phone: None,
        error: None,
        sent: false,
    });
    assert!(matches!(
        app.dispatch(Action::LinkDiscordPassword {
            login: "alice@example.com".into(),
            password: "hunter22".into(),
        })
        .as_slice(),
        [Effect::LinkDiscordPassword { login, password, undelete: false }]
            if login == "alice@example.com" && password == "hunter22"
    ));
    assert_eq!(app.state.discord_link, Some(DiscordLink::Checking));
    app.linking(Progress::Location {
        login: "alice@example.com".into(),
        password: Secret::new("hunter22"),
        phone: None,
        error: Some(crate::discord_link::LOCATION_AGAIN.into()),
        sent: false,
    });
    assert!(matches!(
        &app.state.discord_link,
        Some(DiscordLink::Location { error: Some(error), .. })
            if error == crate::discord_link::LOCATION_AGAIN
    ));
}
