//! Bot Accounts: Add a Bot Account in Switch Accounts, the BOT badge, and
//! what hides while BACKCORD runs as a bot.

use backcord_core::{chat::SavedAccount, tweaks::Tweak};
use iced::widget::Id;

use super::{change, interact, preview, shows};
use crate::{app::Message, status::Event};

/// The popover open on Switch Accounts' list, with two accounts kept.
fn switch_accounts(app: &mut crate::app::App) {
    // Tall enough that the card, which scrolls in a short window, shows
    // the bot's field under its rows.
    let tall = iced::Size::new(app.shell.frame.width, 1200.0);
    app.shell.frame = tall;
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(tall)));
    change(app, |state| {
        state.discord_linked = true;
        state.discord_user = Some("42".into());
    });
    // Open without asking the credential store for the accounts kept.
    app.status.popover = Some(Default::default());
    let _ = app.update(Message::Status(Event::Accounts));
    change(app, |state| {
        state.saved_accounts = vec![
            SavedAccount {
                id: "7".into(),
                name: "Helper".into(),
                avatar: None,
            },
            SavedAccount {
                id: "8".into(),
                name: "Sam".into(),
                avatar: None,
            },
        ];
    });
}

#[test]
fn bot_accounts_adds_a_bot_from_switch_accounts_and_marks_it() {
    let (mut app, _folder) = preview();
    switch_accounts(&mut app);
    assert!(shows(&app, "Add an Account"));
    assert!(
        !shows(&app, "Add a Bot Account"),
        "off until Plugins turns it on"
    );
    assert!(!shows(&app, "BOT"));

    app.layout
        .prefs
        .tweaks
        .insert(Tweak::BotAccounts.key().to_owned(), true);
    assert!(shows(&app, "Add a Bot Account"));
    assert!(shows(&app, "Helper") && shows(&app, "Sam"));
    // Which accounts are bots is the process's, as the credential store
    // lists them: another test listing its own may take this one's place.
    let badged = (0..20).any(|_| {
        backcord_core::backcord_discord::botlogin::listed(["7".to_owned()].into());
        shows(&app, "BOT")
    });
    assert!(badged, "the bot wears its badge");

    // Its row opens the token's field, which keeps what's typed out of
    // any log line.
    interact(&mut app, |ui| {
        ui.click("Add a Bot Account").expect("the row");
    });
    assert!(shows(&app, "Add"));
    interact(&mut app, |ui| {
        ui.click(Id::new("bot-token")).expect("the token's field");
        ui.typewrite("a-bot-token");
    });
    let typed = Event::BotToken(crate::status::Hidden("a-bot-token".into()));
    assert!(!format!("{typed:?}").contains("a-bot-token"));
    // The row again closes it, and forgets what was typed.
    interact(&mut app, |ui| {
        ui.click("Add a Bot Account").expect("the row");
    });
    assert!(!shows(&app, "Add"));

    app.layout.prefs.tweaks.clear();
    backcord_core::backcord_discord::botlogin::listed(Default::default());
    assert!(!shows(&app, "Add a Bot Account"));
}

/// An account Discord signed out keeps its place in Switch Accounts, says to
/// log in again, and brings the sign-in with what it signs in with typed;
/// with as many accounts as BACKCORD keeps, another isn't added.
#[test]
fn switch_accounts_offers_a_signed_out_account_again_and_says_when_full() {
    let (mut app, _folder) = preview();
    switch_accounts(&mut app);
    assert!(!shows(&app, "Log in again"));
    change(&mut app, |state| {
        state.signed_out_accounts = vec![backcord_core::chat::SignedOutAccount {
            id: "9".into(),
            name: "Robin".into(),
            avatar: None,
            sign_in_name: Some("robin@example.com".into()),
            before: 1,
        }];
    });
    assert!(shows(&app, "Robin") && shows(&app, "Log in again"));
    interact(&mut app, |ui| {
        ui.click("Log in again").expect("the account's row");
    });
    assert_eq!(app.sign_in.username, "robin@example.com");
    // Another, whose name isn't known: the last one's doesn't stay.
    change(&mut app, |state| {
        state.signed_out_accounts[0].id = "8".into();
        state.signed_out_accounts[0].sign_in_name = None;
    });
    let _ = app.update(Message::SignIn(crate::signin::Event::SignInAgain(
        "8".into(),
    )));
    assert_eq!(app.sign_in.username, "");

    change(&mut app, |state| {
        state.busy = false;
        state.notice = None;
        let kept = state.saved_accounts[0].clone();
        state.saved_accounts = (0..backcord_core::backcord_discord::token::MOST_SAVED)
            .map(|index| SavedAccount {
                id: format!("9{index}"),
                ..kept.clone()
            })
            .collect();
    });
    let _ = app.update(Message::Status(Event::AddAccount));
    assert!(
        app.client
            .state()
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("accounts at most"))
    );
}
