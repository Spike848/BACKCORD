//! Sign-in: the screen without an account, linking Discord by code or
//! token, two-factor prompts and a saved account restoring.

use backcord_core::chat::{Event, MfaMethod};
use iced::{
    keyboard::{self, key},
    widget::Id,
};

#[cfg(not(feature = "matrix"))]
use super::present;
use super::{a_picture_shown, change, interact, local, preview, shows, start};
#[cfg(not(feature = "matrix"))]
use crate::app::Message;
use crate::mfa;
#[cfg(not(feature = "matrix"))]
use crate::signin;

#[test]
#[cfg(not(feature = "matrix"))]
fn without_an_account_the_sign_in_screen_shows_and_the_preview_leaves_it() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    assert!(!crate::signin::workspace(&app));
    assert!(shows(&app, "Welcome back!"));
    if signin::MATRIX {
        assert!(shows(&app, "Use your existing Matrix account."));
    } else {
        assert!(shows(&app, "Log in with QR Code"));
        interact(&mut app, |ui| {
            ui.click("Log in with token").expect("the token's button");
        });
        interact(&mut app, |ui| {
            ui.click(Id::new(signin::TOKEN)).expect("the token's field");
            ui.typewrite("a-token");
        });
        assert_eq!(app.sign_in.token, "a-token");
        assert!(shows(&app, "Log In"));
        // Neither a log line of what's typed nor of the screen tells it.
        let typed = signin::Event::Token("a-token".into());
        assert!(!format!("{typed:?}").contains("a-token"));
        assert!(!format!("{:?}", app.sign_in).contains("a-token"));
    }
    let preview = if signin::MATRIX {
        "Explore local preview"
    } else {
        "Local preview"
    };
    // With the token's field open the page scrolls, the preview's link
    // under a 760 px window: a taller one has it in view.
    app.shell.frame = iced::Size::new(1120.0, 1000.0);
    crate::window_bar::fit_window(&mut app);
    interact(&mut app, |ui| {
        ui.click(preview).expect("the preview");
    });
    assert!(crate::signin::workspace(&app));
    assert!(shows(&app, "general"));
}

/// The card in a window `width` by `height` (`fit_window` as a resize
/// does): its bounds, and every text in view with its own.
#[cfg(not(feature = "matrix"))]
fn sign_in_card(
    app: &mut crate::app::App,
    width: f32,
    height: f32,
) -> (iced::Rectangle, Vec<(String, iced::Rectangle)>) {
    use iced_test::selector::Candidate;
    app.shell.frame = iced::Size::new(width, height);
    crate::window_bar::fit_window(app);
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let card_id = Id::new(signin::CARD);
    let (mut card, mut texts) = (None, Vec::new());
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Container {
                id: Some(id),
                bounds,
                ..
            } if *id == card_id => card = Some(bounds),
            Candidate::Text {
                content,
                bounds,
                visible_bounds: Some(_),
                ..
            } => texts.push((content.to_owned(), bounds)),
            _ => {}
        }
        None::<()>
    });
    (card.expect("the card"), texts)
}

/// Discord's card: its welcome, the email or phone number and password with
/// the way back to it, Log In and Register, then under "or" the token's
/// button; the QR code's side beside them in a window 830 px wide or more,
/// gone in a narrower one. From a wide window to a phone's, and at twice
/// the zoom (half the room), every text of the card stays inside it.
#[test]
#[cfg(not(feature = "matrix"))]
fn the_sign_in_card_is_laid_out_as_discords_and_fits_any_window() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    for (width, height, qr) in [
        (1120.0, 760.0, true),
        (signin::QR_FROM, 600.0, true),
        (signin::QR_FROM - 1.0, 700.0, false),
        (560.0, 380.0, false),
        (360.0, 640.0, false),
    ] {
        let (card, texts) = sign_in_card(&mut app, width, height);
        assert_eq!(shows(&app, "Log in with QR Code"), qr, "{width} px wide");
        for words in [
            "Welcome back!",
            "We're so excited to see you again!",
            "Email or phone number",
            "Password",
            "Forgot your password?",
            "Log In",
            "Need an account?",
            "Register",
            "or",
            "Log in with token",
        ] {
            assert!(present(&app, words), "{words:?} at {width} px");
        }
        assert!(
            card.x >= 0.0 && card.x + card.width <= width + 0.5,
            "the card fits {width} px: {card:?}"
        );
        for (words, bounds) in texts.iter().filter(|(_, bounds)| bounds.intersects(&card)) {
            assert!(
                bounds.x >= card.x - 0.5
                    && bounds.y >= card.y - 0.5
                    && bounds.x + bounds.width <= card.x + card.width + 0.5
                    && bounds.y + bounds.height <= card.y + card.height + 0.5,
                "{words:?} stays in the card at {width} px: {bounds:?} in {card:?}"
            );
        }
    }
    // Wide, the QR code's side is right of the form, the line between.
    let (_, texts) = sign_in_card(&mut app, 1120.0, 760.0);
    let at = |words: &str| {
        texts
            .iter()
            .find(|(content, _)| content == words)
            .map(|(_, bounds)| *bounds)
            .unwrap_or_else(|| panic!("{words:?}"))
    };
    assert!(at("Log in with QR Code").x > at("Log In").x + at("Log In").width);
    assert!(at("Welcome back!").y < at("Email or phone number").y);
    assert!(at("Log In").y < at("or").y && at("or").y < at("Log in with token").y);
}

/// "Log in with token", under "or": it opens its field, and with a token
/// in it, the button sends it; the core links with that token, and the
/// check takes the card over until Discord answers.
#[test]
#[cfg(not(feature = "matrix"))]
fn log_in_with_token_opens_its_field_and_links_with_the_token() {
    use backcord_core::application::{Action, DiscordLink, Effect};
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    assert!(!present(&app, "Discord token"), "closed at first");
    interact(&mut app, |ui| {
        ui.click("Log in with token").expect("the token's button");
    });
    assert!(app.sign_in.token_open);
    interact(&mut app, |ui| {
        ui.click(Id::new(signin::TOKEN)).expect("the token's field");
        ui.typewrite("a-token");
    });
    // Its click, not run here: it would reach Discord.
    let sent: Vec<Message> = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click("Log in with token").expect("the token's button");
        ui.into_messages().collect()
    };
    assert!(
        sent.iter()
            .any(|message| matches!(message, Message::SignIn(signin::Event::LinkToken))),
        "the token's button sends it"
    );
    let token = app.sign_in.token.clone();
    let effects = app.client.app.dispatch(Action::LinkDiscordToken(token));
    assert!(
        matches!(&effects[..], [Effect::LinkDiscordToken(token)] if token == "a-token"),
        "linking with the token"
    );
    assert!(matches!(
        app.client.state().discord_link,
        Some(DiscordLink::Checking)
    ));
    assert!(!shows(&app, "Welcome back!"), "the check takes the card");
    assert!(shows(&app, "Back"));
}

/// A portable BACKCORD on a PC it wasn't signed in on says the login stayed on
/// the other; anywhere else nothing is said.
#[test]
#[cfg(not(feature = "matrix"))]
fn a_portable_backcord_says_its_login_stayed_on_the_other_pc() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    let words = "This portable BACKCORD has your settings, but a login can't move to another PC: it stays protected on the one where you signed in. Sign in again here.";
    let _ = app.sync();
    assert_eq!(app.sign_in.elsewhere, Some(false), "it isn't portable");
    assert!(!shows(&app, words));
    std::fs::write(folder.path().join("discord-account.json"), "{}").expect("an account");
    assert!(signin::signed_in_elsewhere(folder.path(), true));
    assert!(!signin::signed_in_elsewhere(folder.path(), false));
    app.sign_in.elsewhere = Some(true);
    assert!(shows(&app, words));
    app.client.app.state.account = Some("1".into());
    let _ = app.sync();
    assert_eq!(app.sign_in.elsewhere, Some(false), "signed in here");
}

#[test]
#[cfg(not(feature = "matrix"))]
fn a_pasted_token_goes_once_the_account_is_linked() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    let _ = app.update(Message::SignIn(signin::Event::OpenToken));
    let _ = app.update(Message::SignIn(signin::Event::Token("a-token".into())));
    // Refused, it stays to fix.
    let _ = app.sync();
    assert_eq!(app.sign_in.token, "a-token");
    // Linked, it goes, and its field with it.
    app.client.app.state.account = Some("1".into());
    let _ = app.sync();
    assert!(app.sign_in.token.is_empty());
    assert!(!app.sign_in.token_open);
}

#[test]
#[cfg(not(feature = "matrix"))]
fn linking_shows_the_code_then_who_scanned_it() {
    use backcord_core::{
        application::{DiscordLink, QrLink},
        discord_link::Progress,
    };
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    // As the card starts it, without reaching Discord.
    app.client.app.state.discord_qr = Some(QrLink::Starting);
    let _ = app.sync();
    assert!(shows(&app, "Getting a code..."));
    let _ = app.update(Message::LinkingQr(Progress::Code(
        "https://discord.com/ra/a-code".into(),
    )));
    assert!(app.sign_in.code.is_some(), "the QR code drawn");
    assert!(shows(&app, "Log in with QR Code"));
    assert!(shows(
        &app,
        "Scan this with the Discord mobile app to log in instantly."
    ));
    // A password typed beside it goes its own way: the code stays.
    app.client.app.state.discord_link = Some(DiscordLink::Checking);
    let _ = app.update(Message::Linking(Progress::Failed("Wrong.".into())));
    assert!(app.sign_in.code.is_some(), "the code kept beside the form");
    let _ = app.update(Message::LinkingQr(Progress::Scanned {
        name: "riley".into(),
        avatar: String::new(),
    }));
    assert!(app.sign_in.code.is_none(), "the code let go");
    assert!(shows(&app, "riley"));
    assert!(shows(&app, "Confirm on your phone"));
    assert!(shows(&app, "Not you? Start over"));
    let _ = app.update(Message::LinkingQr(Progress::Failed("It broke.".into())));
    assert!(shows(&app, "It broke."));
    assert!(shows(&app, "Try again"), "to try again");
}

#[test]
fn a_held_request_asks_for_a_code_and_cancelling_closes_the_prompt() {
    let (mut app, _folder) = preview();
    app.client.apply(Event::MfaRequired {
        id: 7,
        methods: vec![MfaMethod::App, MfaMethod::Backup],
    });
    let _ = app.sync();
    assert!(shows(&app, "Multi-Factor Authentication"));
    assert!(shows(
        &app,
        "Enter the 6-digit code from your authenticator app."
    ));
    interact(&mut app, |ui| {
        ui.click(Id::new(mfa::CODE)).expect("the code's field");
        ui.typewrite("123456");
    });
    // Enter sends once the code is whole, in the view built after it.
    interact(&mut app, |ui| {
        ui.click(Id::new(mfa::CODE)).expect("the code's field");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    let prompt = app.client.app.mfa_prompt().expect("the prompt");
    assert_eq!(prompt.code, "123456");
    assert!(prompt.busy, "confirming");
    assert!(shows(&app, "Confirming..."));
    // Discord turned it down: the prompt stays for another try.
    app.client.apply(Event::MfaFinished {
        id: 7,
        result: Err("Invalid two-factor code".into()),
    });
    let _ = app.sync();
    assert!(shows(&app, "Invalid two-factor code"));
    // The other way lists the methods, and a backup code warns first.
    interact(&mut app, |ui| {
        ui.click("Verify with something else")
            .expect("the other way");
    });
    interact(&mut app, |ui| {
        ui.click("Use a backup code").expect("a backup code");
    });
    assert!(shows(&app, "Slow down! Are you sure?"));
    assert_eq!(app.mfa.wait.left, 10, "the button waits");
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("Cancel");
    });
    assert!(app.client.app.mfa_prompt().is_none());
    assert!(!shows(&app, "Multi-Factor Authentication"));
}

#[test]
#[cfg(not(feature = "matrix"))]
fn a_saved_account_restoring_at_start_shows_only_the_notice_until_it_fails() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    // As a start on a saved account leaves the core, without reaching it.
    let state = &mut app.client.app.state;
    state.busy = true;
    state.notice = Some("Connecting to Discord...".into());
    app.sign_in.starting = true;
    let _ = app.sync();
    assert!(shows(&app, "Connecting to Discord..."));
    // Under it, one of Discord's loading tips.
    assert!(shows(&app, crate::loading_tips::tip(app.sign_in.tip)));
    assert!(!shows(&app, "Welcome back!"));
    let state = &mut app.client.app.state;
    state.busy = false;
    state.notice = Some("Discord said no.".into());
    let _ = app.sync();
    assert!(!app.sign_in.starting);
    assert!(shows(&app, "Welcome back!"));
}

#[test]
fn the_sign_in_screen_lets_go_of_the_timelines_pictures() {
    let (mut app, _folder) = preview();
    let _picture = a_picture_shown(&mut app);
    change(&mut app, |state| state.preview = false);
    assert!(!crate::signin::workspace(&app));
    drop(app.view());
    assert!(app.win.pictures.fitter.borrow().is_empty(), "the copy went");
}

#[test]
fn the_window_says_backcord_closed_unexpectedly_with_its_report_until_dismissed() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    assert!(!shows(&app, crate::banners::CRASHED));
    let report = folder.path().join("crash-20261204-120000.txt");
    std::fs::write(&report, "BACKCORD closed unexpectedly.\nPanic: boom").expect("a report");
    app.shell.crash_report = Some(report);
    assert!(
        shows(&app, crate::banners::CRASHED),
        "over the sign-in card"
    );
    assert!(shows(&app, "Open folder") && shows(&app, "Copy report"));
    // Copying reads the report; opening its folder opens nothing here.
    for act in [
        crate::shell::CrashReport::Copy,
        crate::shell::CrashReport::OpenFolder,
    ] {
        let _ = app.update(crate::app::Message::Shell(
            crate::shell::Event::CrashReport(act),
        ));
        assert!(shows(&app, crate::banners::CRASHED), "still there");
    }
    interact(&mut app, |ui| {
        ui.click("Dismiss").expect("Dismiss");
    });
    assert!(!shows(&app, crate::banners::CRASHED));
    assert_eq!(app.shell.crash_report, None);
}

/// The words `main`'s `update::trial` hands over, Italian too.
#[test]
fn the_window_says_the_version_before_is_back_until_dismissed() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    let words = "BACKCORD v2.0.0 didn't start as it should several times in a row, so v1.9.9 is back. Your settings stay. That version isn't offered again.";
    app.shell.went_back = Some(words.to_owned());
    assert!(shows(&app, words), "over the sign-in card");
    {
        let _italian = backcord_iced_kit::i18n::italian_here();
        let said = backcord_iced_kit::i18n::t(words);
        assert!(said.contains("v2.0.0") && said.contains("è tornata la v1.9.9"));
    }
    interact(&mut app, |ui| {
        ui.click("Dismiss").expect("Dismiss");
    });
    assert_eq!(app.shell.went_back, None);
}

/// The crash report on a disk that doesn't answer, here a pipe nobody writes
/// to: Copy report leaves the window going.
#[cfg(target_os = "linux")]
#[test]
fn copying_a_crash_report_waits_for_no_slow_disk() {
    let folder = tempfile::tempdir().expect("test folder");
    let report = folder.path().join("crash-20261204-120000.txt");
    let made = std::process::Command::new("mkfifo").arg(&report).status();
    assert!(made.expect("mkfifo runs").success());
    let (done, waited) = std::sync::mpsc::channel();
    // An App stays on the thread it's made on.
    std::thread::spawn(move || {
        let folder = tempfile::tempdir_in(local()).expect("test folder");
        let mut app = start(&folder, false);
        app.shell.crash_report = Some(report);
        let _ = app.update(crate::app::Message::Shell(
            crate::shell::Event::CrashReport(crate::shell::CrashReport::Copy),
        ));
        done.send(()).ok();
    });
    let copied = waited.recv_timeout(std::time::Duration::from_secs(60));
    assert!(copied.is_ok(), "the window waited for the disk");
}

#[test]
fn the_sign_in_screen_says_the_settings_didnt_read_until_dismissed() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    let recovered = crate::layout::Recovered::Reset;
    assert!(!shows(&app, recovered.words()));
    app.shell.settings_notice = Some(recovered);
    assert!(shows(&app, recovered.words()));
    interact(&mut app, |ui| {
        ui.click("Dismiss").expect("Dismiss");
    });
    assert!(!shows(&app, recovered.words()));
}

#[test]
fn the_window_says_the_settings_cant_be_saved_until_they_are() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    let words = crate::layout::Recovered::Unsaved.words();
    let mut heard = |unsaved, shown: bool| {
        let _ = app.update(crate::app::Message::Shell(crate::shell::Event::Heard(
            crate::desktop::Heard::SettingsUnsaved(unsaved),
        )));
        assert_eq!(shows(&app, words), shown);
    };
    heard(true, true);
    heard(false, false);
}

#[test]
fn the_window_says_the_disk_is_full_but_not_over_the_settings_notice() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    let (full, unsaved) = (
        crate::layout::Recovered::Full.words(),
        crate::layout::Recovered::Unsaved.words(),
    );
    let heard = |app: &mut crate::app::App, heard| {
        let _ = app.update(crate::app::Message::Shell(crate::shell::Event::Heard(
            heard,
        )));
    };
    heard(&mut app, crate::desktop::Heard::DiskFull);
    assert!(shows(&app, full));
    heard(&mut app, crate::desktop::Heard::SettingsUnsaved(true));
    assert!(shows(&app, unsaved) && !shows(&app, full));
    heard(&mut app, crate::desktop::Heard::DiskFull);
    assert!(shows(&app, unsaved) && !shows(&app, full));
}

#[test]
#[cfg(not(feature = "matrix"))]
fn the_sign_in_screen_says_the_gpu_failed_until_dismissed() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    assert!(!shows(&app, crate::graphics::NOTICE));
    app.shell.gpu_notice = true;
    assert!(shows(&app, crate::graphics::NOTICE));
    assert!(shows(&app, "Welcome back!"), "over the card");
    interact(&mut app, |ui| {
        ui.click("Dismiss").expect("Dismiss");
    });
    assert!(!shows(&app, crate::graphics::NOTICE));
}

#[test]
fn back_on_the_sign_in_screen_the_matrix_id_takes_the_keys() {
    let (mut app, _folder) = preview();
    app.client
        .dispatch(backcord_core::application::Action::Logout);
    assert!(!crate::signin::workspace(&app), "the preview is left");
    // Its field (Discord's email or phone number) is focused once, as the
    // screen comes back.
    let focus = app.sign_in.sync(app.client.state(), app.client.root());
    assert_eq!(focus.units(), 1);
    let again = app.sign_in.sync(app.client.state(), app.client.root());
    assert_eq!(again.units(), 0);
}

/// The screens for what Discord asks besides a password: a new login
/// location, a forgotten password, an account taken back, and a suspended
/// account's review. Each is a phase of the linking the core drives; its
/// secrets stay out of the screen's log lines.
#[test]
#[cfg(not(feature = "matrix"))]
fn the_recovery_screens_show_what_discord_asks_for() {
    use backcord_core::{
        application::{DiscordLink, Done, PasswordKind, Recover, Secret, Suspension},
        chat::{Appeal, Standing, StandingState, Violation},
        discord_link::Progress,
    };
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    // As signing in starts it, without reaching Discord.
    app.client.app.state.discord_link = Some(DiscordLink::Checking);
    // A new location, by email: paste the link.
    let _ = app.update(Message::Linking(Progress::Location {
        login: "alice@example.com".into(),
        password: Secret::new("hunter22"),
        phone: None,
        error: Some("Invalid verification token.".into()),
        sent: false,
    }));
    assert!(shows(&app, "Verify Login Location"));
    assert!(shows(&app, "Invalid verification token."));
    interact(&mut app, |ui| {
        ui.click(Id::new(signin::recover::TEXT))
            .expect("the link's field");
        ui.typewrite("https://discord.com/authorize-ip#token=abc");
    });
    assert_eq!(
        app.sign_in.recover,
        "https://discord.com/authorize-ip#token=abc"
    );
    assert!(!format!("{:?}", signin::Event::RecoverText("abc".into())).contains("abc"));
    assert!(!format!("{:?}", app.sign_in).contains("abc"));
    // Sent, the typed link goes with its screen.
    let _ = app.update(Message::SignIn(signin::Event::RecoverStep));
    assert!(matches!(
        app.client.state().discord_link,
        Some(DiscordLink::Checking)
    ));
    assert!(app.sign_in.recover.is_empty());
    // By phone: the code, and asking for it again.
    let _ = app.update(Message::Linking(Progress::Location {
        login: "+393331234567".into(),
        password: Secret::new("hunter22"),
        phone: Some("+393331234567".into()),
        error: None,
        sent: false,
    }));
    assert!(shows(&app, "Verify your phone number"));
    assert!(shows(&app, "Didn't get a code? Resend Code"));
    let _ = app.update(Message::Linking(Progress::Resent(None)));
    assert!(shows(&app, "We sent you a new code."));

    // The forgotten password's screen from the sign-in card, and the link's.
    let _ = app.update(Message::SignIn(signin::Event::Back));
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Forgot your password?").expect("its link");
    });
    assert!(shows(
        &app,
        "Enter the email or phone number of your account. Discord sends you what you need to get back in."
    ));
    let _ = app.update(Message::Linking(Progress::Recover(Recover::Link {
        intent: backcord_core::application::LinkIntent::OneTimeLogin,
        phone: None,
        error: None,
        sent: false,
    })));
    assert!(shows(&app, "Check your email for a login link"));
    // An account taken back asks for the new password, then says it's done.
    let _ = app.update(Message::Linking(Progress::Recover(Recover::NewPassword {
        kind: PasswordKind::Revert,
        token: Secret::new("t"),
        error: None,
    })));
    assert!(shows(&app, "Account Recovery"));
    assert!(shows(&app, "Start recovery process"));
    let _ = app.update(Message::Linking(Progress::Recover(Recover::Done(
        Done::Reverted("alice@example.com".into()),
    ))));
    assert!(shows(&app, "Account recovery successful!"));
    assert!(shows(&app, "Back"));

    // A suspended account: its violation, and the form to ask a review.
    let _ = app.update(Message::Linking(Progress::Suspended(Suspension {
        token: Secret::new("suspended-token"),
        standing: Some(Standing {
            state: StandingState::Suspended,
            violations: vec![Violation {
                id: "9".into(),
                description: "Spam".into(),
                server: None,
                explainer: None,
                actions: vec!["Account suspended".into()],
                at: None,
                expires: None,
                appeal: Appeal::InApp,
            }],
        }),
        notice: None,
        error: None,
    })));
    assert!(shows(&app, "Your account is suspended"));
    assert!(shows(&app, "You broke Discord's rules for Spam"));
    interact(&mut app, |ui| {
        ui.click("Request a review").expect("the review's button");
    });
    assert_eq!(app.sign_in.review.as_deref(), Some("9"));
    assert!(shows(&app, "Why are you asking for a review?"));
    interact(&mut app, |ui| {
        ui.click("I don't agree with the penalty")
            .expect("a reason");
    });
    assert_eq!(app.sign_in.signal, Some(2));
    // A note longer than Discord takes stops at its length.
    let _ = app.update(Message::SignIn(signin::Event::ReviewNote(
        "è".repeat(backcord_core::application::REVIEW_NOTE_LENGTH + 5),
    )));
    assert_eq!(
        app.sign_in.note.chars().count(),
        backcord_core::application::REVIEW_NOTE_LENGTH
    );
    let _ = app.update(Message::SignIn(signin::Event::ReviewNote(
        "One message.".into(),
    )));
    let _ = app.update(Message::SignIn(signin::Event::ReviewSend));
    assert!(app.sign_in.review_sent, "on its way");
    let answered = |notice: Option<&str>, error: Option<&str>, appeal| {
        Progress::Suspended(Suspension {
            token: Secret::new("suspended-token"),
            standing: Some(Standing {
                state: StandingState::Suspended,
                violations: vec![Violation {
                    id: "9".into(),
                    description: "Spam".into(),
                    server: None,
                    explainer: None,
                    actions: vec!["Account suspended".into()],
                    at: None,
                    expires: None,
                    appeal,
                }],
            }),
            notice: notice.map(str::to_owned),
            error: error.map(str::to_owned),
        })
    };
    // Refused: the form stays as written, to send again.
    let _ = app.update(Message::Linking(answered(
        None,
        Some("Try again."),
        Appeal::InApp,
    )));
    assert!(!app.sign_in.review_sent);
    assert_eq!(app.sign_in.review.as_deref(), Some("9"));
    assert_eq!(
        (app.sign_in.signal, app.sign_in.note.as_str()),
        (Some(2), "One message.")
    );
    // Taken: the form goes.
    let _ = app.update(Message::SignIn(signin::Event::ReviewSend));
    let _ = app.update(Message::Linking(answered(
        Some("We have received your request."),
        None,
        Appeal::Pending,
    )));
    assert!(app.sign_in.review.is_none() && app.sign_in.note.is_empty());
}

/// A password reset for an account with two-factor authentication: the
/// code of the method in use, the list "Verify with something else" opens,
/// a texted code and where it went, and a passkey, which takes Windows
/// and Discord's request. A link from Discord's email handed to BACKCORD opens the recovery.
#[test]
#[cfg(not(feature = "matrix"))]
fn a_two_factor_reset_asks_for_the_code() {
    use backcord_core::{
        application::{DiscordLink, Recover, ResetMfa, Secret},
        chat::MfaMethod,
        discord_link::Progress,
    };
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    app.client.app.state.discord_link = Some(DiscordLink::Checking);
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
    let _ = app.update(Message::Linking(Progress::Recover(Recover::Mfa(
        asked.clone(),
    ))));
    assert!(shows(&app, "Multi-Factor Authentication"));
    assert!(shows(
        &app,
        "Enter the 6-digit code from your authenticator app."
    ));
    assert!(shows(&app, "Back"));
    interact(&mut app, |ui| {
        ui.click(Id::new(signin::recover::TEXT))
            .expect("the code's field");
        ui.typewrite("123456");
    });
    assert_eq!(app.sign_in.recover, "123456");
    let _ = app.update(Message::SignIn(signin::Event::RecoverStep));
    assert!(matches!(
        app.client.state().discord_link,
        Some(DiscordLink::Checking)
    ));
    assert!(app.sign_in.recover.is_empty(), "the code goes once sent");

    // Refused, it says why; another method is a click away.
    let _ = app.update(Message::Linking(Progress::Recover(Recover::Mfa(
        ResetMfa {
            error: Some("Invalid two-factor code".into()),
            ..asked
        },
    ))));
    assert!(shows(&app, "Invalid two-factor code"));
    interact(&mut app, |ui| {
        ui.click("Verify with something else").expect("its link");
    });
    assert!(shows(&app, "Use your authenticator app"));
    assert!(shows(&app, "Use a passkey or security key"));
    interact(&mut app, |ui| {
        ui.click("Use a code sent to your phone")
            .expect("the texted code");
    });
    assert!(shows(&app, "Discord is sending a code to your phone."));
    let _ = app.update(Message::Linking(Progress::ResetTexted(Ok(
        "+*******4567".into()
    ))));
    assert!(shows(
        &app,
        "Enter the 6-digit code Discord sent to +*******4567."
    ));
    assert!(shows(&app, "Didn't get a code? Resend Code"));
    // A passkey with no request of Discord's to answer can't be used.
    let _ = app.update(Message::SignIn(signin::Event::ResetMethods));
    let _ = app.update(Message::SignIn(signin::Event::ResetMethod(
        MfaMethod::Passkey,
    )));
    assert!(shows(
        &app,
        "Passkeys and security keys work in BACKCORD on Windows only. Use another method, or reset your password in Discord's app."
    ));
    // No secret shows in the screen's log lines.
    assert!(!format!("{:?}", app.client.state().discord_link).contains("reset-ticket"));

    // A reset link from Discord's email, handed to BACKCORD.
    let _ = app.update(Message::SignIn(signin::Event::Back));
    let event = signin::Event::EmailLink("https://discord.com/reset#token=t".into());
    assert!(!format!("{event:?}").contains("token=t"));
    let _ = app.update(Message::SignIn(event));
    // It waits in its field: nothing goes to Discord before Continue.
    assert!(matches!(
        app.client.state().discord_link,
        Some(DiscordLink::Recover(Recover::Link { .. }))
    ));
    assert_eq!(app.sign_in.recover, "https://discord.com/reset#token=t");
    assert!(shows(&app, "A link from Discord's email"));
    // One that logs in at once says so.
    let link = "https://discord.com/login/one-time#token=t";
    let _ = app.update(Message::SignIn(signin::Event::EmailLink(link.into())));
    let does = backcord_core::discord::email_link_does(link).expect("it acts");
    assert!(shows(&app, does));
    let _ = app.update(Message::SignIn(signin::Event::RecoverStep));
    assert!(matches!(
        app.client.state().discord_link,
        Some(DiscordLink::Checking)
    ));
}

/// Register opens Discord's form on the card: its fields, the terms, the
/// fallback to Discord's page and the way back. With long names that have
/// no spaces and Discord's long Italian words under every field, from a
/// phone's window to a wide one every word stays inside the card, wrapped.
#[test]
#[cfg(not(feature = "matrix"))]
fn the_register_form_keeps_its_words_inside_the_card() {
    use backcord_core::application::UsernameCheck;
    use signin::register::Field;
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    interact(&mut app, |ui| {
        ui.click("Register").expect("Register");
    });
    assert!(app.sign_in.register.is_some());
    for words in [
        "Create an account",
        "Email",
        "Display Name",
        "Username",
        "Password",
        "Date of Birth",
        "I have read and agree to Discord's Terms of Service and Privacy Policy.",
        "Continue",
        "Register on Discord's page in the browser instead",
        "Already have an account?",
    ] {
        assert!(present(&app, words), "{words:?}");
    }
    const LONG: &str = "UnNomeUtenteLunghissimoSenzaNessunoSpazioCheNonFinisceMai_1234567890";
    const WORDS: &str = "L'indirizzo email è già registrato con un altro account: accedi oppure recupera la password dimenticata dalla pagina di accesso di Discord.";
    let form = app.sign_in.register.as_mut().expect("the form");
    for (which, words) in [
        (Field::Email, format!("{LONG}@esempio.example.com")),
        (Field::DisplayName, LONG.to_owned()),
        (Field::Username, LONG.to_owned()),
        (Field::Password, "una-password-lunga".to_owned()),
        (Field::Day, "17a".to_owned()),
        (Field::Month, "5".to_owned()),
        (Field::Year, "19901".to_owned()),
    ] {
        form.set(which, words);
    }
    // The date's fields keep digits, as many as a date has.
    assert_eq!((form.day.as_str(), form.year.as_str()), ("17", "1990"));
    assert!(form.account().ready() == form.consent);
    // The password typed doesn't show in a log line.
    let typed = signin::Event::RegisterText(Field::Password, "una-password-lunga".into());
    assert!(!format!("{typed:?}").contains("una-password"));
    change(&mut app, |state| {
        state.registration.username = Some(UsernameCheck {
            name: LONG.into(),
            free: Some(false),
        });
        state.registration.errors = [
            "email",
            "global_name",
            "username",
            "password",
            "date_of_birth",
            "consent",
            "invite",
        ]
        .into_iter()
        .map(|field| (field.to_owned(), format!("{WORDS} {LONG}")))
        .collect();
    });
    assert!(present(
        &app,
        "This username is unavailable. Try adding numbers, letters, underscores _ , or periods."
    ));
    for width in [1120.0, 560.0, 360.0] {
        let (card, texts) = sign_in_card(&mut app, width, 2400.0);
        assert!(
            card.x >= 0.0 && card.x + card.width <= width + 0.5,
            "the card fits {width} px: {card:?}"
        );
        assert!(
            texts
                .iter()
                .filter(|(words, _)| words.contains(WORDS))
                .count()
                >= 7,
            "Discord's words under every field at {width} px"
        );
        for (words, bounds) in texts.iter().filter(|(_, bounds)| bounds.intersects(&card)) {
            assert!(
                bounds.x >= card.x - 0.5 && bounds.x + bounds.width <= card.x + card.width + 0.5,
                "{words:?} stays in the card at {width} px: {bounds:?} in {card:?}"
            );
        }
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let spilt: Vec<String> = super::shop::spilling(&mut ui, card)
            .into_iter()
            // The fields' own text scrolls inside them, as typed; the
            // logo sits in the window's corner, not on the card.
            .filter(|found| !found.contains(LONG) || found.contains(WORDS))
            .filter(|found| !found.starts_with("\"BACKCORD\" at"))
            .collect();
        assert!(spilt.is_empty(), "at {width} px: {spilt:#?}");
    }
    // Already have an account? goes back to signing in, the password let go.
    interact(&mut app, |ui| {
        ui.click("Already have an account?").expect("the way back");
    });
    assert!(app.sign_in.register.is_none());
    assert!(present(&app, "Welcome back!"));
}

/// The sign-in's answers, as Discord's own: a refused login and password
/// said beside both fields; the two-factor step's "Receive auth code via
/// SMS" and, once texted, where the code went; an account its owner
/// disabled or scheduled for deletion, with Restore Account.
#[test]
#[cfg(not(feature = "matrix"))]
fn the_sign_in_answers_as_discords_does() {
    use backcord_core::{
        application::{DiscordLink, INVALID_LOGIN, Secret},
        discord_link::Progress,
    };
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    app.client.app.state.discord_link = Some(DiscordLink::Checking);
    let _ = app.update(Message::Linking(Progress::Failed(INVALID_LOGIN.into())));
    assert!(shows(&app, &format!("- {INVALID_LOGIN}")));

    app.client.app.state.discord_link = Some(DiscordLink::Checking);
    let _ = app.update(Message::Linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: None,
        sms: true,
        texted: None,
        totp: true,
        instance: None,
    }));
    assert!(shows(&app, "Receive auth code via SMS"));
    app.client.app.state.discord_link = Some(DiscordLink::Checking);
    let _ = app.update(Message::Linking(Progress::Mfa {
        ticket: "login-ticket".into(),
        passkey: None,
        error: None,
        sms: true,
        texted: Some("+*******4567".into()),
        totp: true,
        instance: None,
    }));
    assert!(shows(
        &app,
        "We sent a message to +*******4567. Enter the code from it."
    ));
    assert!(shows(&app, "Send the code again"));

    app.client.app.state.discord_link = Some(DiscordLink::Checking);
    let _ = app.update(Message::Linking(Progress::Disabled {
        login: "deleted@example.com".into(),
        password: Secret::new("password"),
        scheduled: true,
    }));
    assert!(shows(&app, "Account Scheduled for Deletion"));
    assert!(shows(&app, "Restore Account"));
    assert!(!format!("{:?}", app.client.state().discord_link).contains("password\""));
}

/// "Can't log in? Reset everything" says what it deletes before it does,
/// and Cancel takes it back.
#[test]
#[cfg(not(feature = "matrix"))]
fn the_reset_button_asks_before_it_resets_everything() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    let mut app = start(&folder, false);
    app.shell.frame = iced::Size::new(1120.0, 1000.0);
    crate::window_bar::fit_window(&mut app);
    assert!(shows(&app, "CAN'T LOG IN? RESET EVERYTHING"));
    interact(&mut app, |ui| {
        ui.click("CAN'T LOG IN? RESET EVERYTHING")
            .expect("the reset button");
    });
    assert!(app.sign_in.wipe_confirm);
    assert!(shows(&app, "Reset everything and restart"));
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("cancel");
    });
    assert!(!app.sign_in.wipe_confirm);
    assert!(!shows(&app, "Reset everything and restart"));
}
