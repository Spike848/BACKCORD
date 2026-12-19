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
