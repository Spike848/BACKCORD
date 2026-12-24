//! The Discord account's settings: Account Info, Password & Security with
//! its devices, and Account Status.

use super::*;
use crate::application::{AccountDialog, AccountField, AccountStep, LogOut, SecurityInput};
use crate::chat::{
    AccountAnswer, AccountChange, AccountInfo, Appeal, BackupCode, Device, Standing, StandingState,
    Violation,
};

/// `discord_server` with Alice's account, its email verified or not, and
/// this device's session "this".
pub(super) fn linked(verified: bool) -> Application {
    let mut app = discord_server();
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.account = Some(backcord_discord::service::Account {
        username: "alice".into(),
        name: "Alice".into(),
        avatar: String::new(),
        decoration: None,
        nameplate: None,
        premium_type: 0,
        mfa_enabled: false,
        has_email: true,
        nsfw_allowed: false,
        nsfw_commands_in_dms: false,
        premium_group: 0,
        reaction_notifications: 0,
        convert_emoticons: true,
        email_verified: verified,
        required_action: None,
        typing_style: None,
        auth_session: Some("this".into()),
    });
    app.apply(discord_event(snapshot));
    app
}

fn input(app: &mut Application, input: SecurityInput) -> Vec<Effect> {
    app.dispatch(Action::Security(input))
}

fn sent(effects: Vec<Effect>) -> Option<DiscordCommand> {
    match <[_; 1]>::try_from(effects).ok()? {
        [Effect::Backend(Command::Discord(command))] => Some(command),
        _ => None,
    }
}

fn change(effects: Vec<Effect>) -> Option<AccountChange> {
    match sent(effects)? {
        DiscordCommand::ChangeAccount(change) => Some(change),
        _ => None,
    }
}

fn device(id: &str) -> Device {
    Device {
        id: id.into(),
        os: Some("Linux".into()),
        platform: Some("Discord Client".into()),
        location: None,
        last_used: None,
        current: false,
    }
}

fn write(app: &mut Application, field: AccountField, text: &str) {
    input(app, SecurityInput::Write(field, text.into()));
}

#[test]
fn devices_list_this_one_first_and_sign_out_after_asking() {
    let mut app = linked(true);
    assert!(matches!(
        sent(input(&mut app, SecurityInput::ListDevices)),
        Some(DiscordCommand::Devices)
    ));
    assert!(
        input(&mut app, SecurityInput::ListDevices).is_empty(),
        "asked once while it loads"
    );
    app.apply(Event::Devices(Ok(vec![
        device("phone"),
        device("this"),
        device("web"),
    ])));
    let devices = &app.state.security.devices;
    let list = devices.list.as_ref().unwrap();
    assert_eq!(list[0].id, "this");
    assert!(list[0].current && !list[1].current);

    // Nothing goes before it's confirmed.
    assert!(input(&mut app, SecurityInput::ConfirmLogOut).is_empty());
    input(
        &mut app,
        SecurityInput::AskLogOut(Some(LogOut::One("phone".into()))),
    );
    assert!(matches!(
        sent(input(&mut app, SecurityInput::ConfirmLogOut)),
        Some(DiscordCommand::LogOutDevices(hashes)) if hashes == ["phone"]
    ));
    assert!(app.state.security.devices.busy);
    app.apply(Event::DevicesLoggedOut {
        hashes: vec!["phone".into()],
        result: Ok(()),
    });
    let devices = &app.state.security.devices;
    assert!(devices.asking.is_none() && !devices.busy);
    assert_eq!(devices.list.as_ref().unwrap().len(), 2);

    // All but this one; a refusal stays said.
    input(&mut app, SecurityInput::AskLogOut(Some(LogOut::Others)));
    assert!(matches!(
        sent(input(&mut app, SecurityInput::ConfirmLogOut)),
        Some(DiscordCommand::LogOutDevices(hashes)) if hashes == ["web"]
    ));
    app.apply(Event::DevicesLoggedOut {
        hashes: vec!["web".into()],
        result: Err("Two-factor authentication was cancelled.".into()),
    });
    let devices = &app.state.security.devices;
    assert_eq!(
        devices.error.as_deref(),
        Some("Two-factor authentication was cancelled.")
    );
    assert_eq!(devices.list.as_ref().unwrap().len(), 2);
}

#[test]
fn a_username_is_checked_and_changed_with_the_password() {
    let mut app = linked(true);
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Username)));
    write(&mut app, AccountField::Name, "Bob");
    let editor = app.state.security.editor.as_ref().unwrap();
    assert!(editor.problem().is_some(), "capitals");
    assert!(input(&mut app, SecurityInput::CheckUsername).is_empty());
    write(&mut app, AccountField::Name, "bob");
    assert!(matches!(
        sent(input(&mut app, SecurityInput::CheckUsername)),
        Some(DiscordCommand::CheckUsername(name)) if name == "bob"
    ));
    app.apply(Event::UsernameChecked {
        username: "bob".into(),
        taken: Ok(true),
    });
    write(&mut app, AccountField::Password, "password");
    let editor = app.state.security.editor.as_ref().unwrap();
    assert!(
        editor
            .problem()
            .unwrap()
            .starts_with("Username is unavailable")
    );
    assert!(!editor.ready());
    write(&mut app, AccountField::Name, "alice_2");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::Username { username, password })
            if username == "alice_2" && password == "password"
    ));
    // A wrong password leaves it open with Discord's words.
    app.apply(Event::AccountChanged(Err(
        "Password: Password does not match.".into(),
    )));
    let editor = app.state.security.editor.as_ref().unwrap();
    assert_eq!(
        editor.error.as_deref(),
        Some("Password: Password does not match.")
    );
    assert!(change(input(&mut app, SecurityInput::Submit)).is_some());
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(
        app.state.security.editor.is_none(),
        "closed, forgetting the password"
    );
    assert_eq!(
        app.state.security.notice.as_deref(),
        Some("Your username changed.")
    );
}

#[test]
fn a_new_password_must_match_and_fit() {
    let mut app = linked(true);
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Password)));
    write(&mut app, AccountField::Password, "old password");
    write(&mut app, AccountField::NewPassword, "short");
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().problem(),
        Some("Must be between 8 and 72 in length.")
    );
    write(&mut app, AccountField::NewPassword, "long enough");
    write(&mut app, AccountField::Confirm, "long enougH");
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().problem(),
        Some("Passwords do not match!")
    );
    assert!(input(&mut app, SecurityInput::Submit).is_empty());
    write(&mut app, AccountField::Confirm, "long enough");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::Password { current, new })
            if current == "old password" && new == "long enough"
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(app.state.security.editor.is_none());
}

#[test]
fn a_verified_email_changes_after_the_code_emailed_to_it() {
    let mut app = linked(true);
    assert!(matches!(
        change(input(
            &mut app,
            SecurityInput::Edit(Some(AccountDialog::Email))
        )),
        Some(AccountChange::SendEmailCode)
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    let editor = app.state.security.editor.as_ref().unwrap();
    assert_eq!(editor.step, Some(AccountStep::Code));
    write(&mut app, AccountField::Code, "123456");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::VerifyEmailCode(code)) if code == "123456"
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::EmailToken(
        "t".into(),
    ))));
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().step,
        Some(AccountStep::Details)
    );
    write(&mut app, AccountField::Name, "not an address");
    write(&mut app, AccountField::Password, "password");
    assert!(input(&mut app, SecurityInput::Submit).is_empty());
    write(&mut app, AccountField::Name, "alice@new.example");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::Email { email, token: Some(token), .. })
            if email == "alice@new.example" && token == "t"
    ));

    // An unverified one changes at once.
    let mut app = linked(false);
    assert!(input(&mut app, SecurityInput::Edit(Some(AccountDialog::Email))).is_empty());
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().step,
        Some(AccountStep::Details)
    );
}

#[test]
fn two_factor_turns_on_with_the_password_then_the_apps_code() {
    let mut app = linked(true);
    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::EnableTwoFactor)),
    );
    write(&mut app, AccountField::Password, "password");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::CheckTotpPassword(password)) if password == "password"
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::PasswordChecked {
        secret: "SECRET".into(),
    })));
    let editor = app.state.security.editor.as_ref().unwrap();
    assert_eq!(
        (editor.step, editor.secret.as_str()),
        (Some(AccountStep::Code), "SECRET")
    );
    write(&mut app, AccountField::Code, "12345");
    assert!(
        input(&mut app, SecurityInput::Submit).is_empty(),
        "six digits"
    );
    write(&mut app, AccountField::Code, "123 456");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::EnableTotp { secret, .. }) if secret == "SECRET"
    ));
    let codes = vec![BackupCode {
        code: "k3m9x2qa".into(),
        consumed: false,
    }];
    app.apply(Event::AccountChanged(Ok(AccountAnswer::BackupCodes(
        codes.clone(),
    ))));
    let editor = app.state.security.editor.as_ref().unwrap();
    assert_eq!(editor.step, Some(AccountStep::Codes));
    assert_eq!(editor.codes, codes);
    assert!(
        editor.password.is_empty() && editor.secret.is_empty(),
        "forgotten"
    );
    assert!(input(&mut app, SecurityInput::Submit).is_empty());
    assert!(app.state.security.editor.is_none(), "Done closes it");
}

#[test]
fn backup_codes_show_with_the_key_emailed() {
    let mut app = linked(true);
    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::BackupCodes)),
    );
    write(&mut app, AccountField::Password, "password");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::BackupCodesChallenge(_))
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::BackupNonce(
        "n".into(),
    ))));
    write(&mut app, AccountField::Code, "backupkey");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::BackupCodes { key, nonce }) if key == "backupkey" && nonce == "n"
    ));
}

#[test]
fn turning_two_factor_off_asks_nothing_more_here() {
    let mut app = linked(true);
    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::DisableTwoFactor)),
    );
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::DisableTotp)
    ));
    // Another doesn't open while Discord answers.
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Password)));
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().editing,
        Some(AccountDialog::DisableTwoFactor)
    );
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert_eq!(
        app.state.security.notice.as_deref(),
        Some("Two-factor authentication is off.")
    );

    // Closed while Discord answers, as Settings close, it's forgotten, and
    // the answer changes nothing.
    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::BackupCodes)),
    );
    app.state.security.notice = None;
    write(&mut app, AccountField::Password, "password");
    assert!(change(input(&mut app, SecurityInput::Submit)).is_some());
    input(&mut app, SecurityInput::Edit(None));
    assert!(app.state.security.editor.is_none());
    app.apply(Event::AccountChanged(Ok(AccountAnswer::BackupNonce(
        "n".into(),
    ))));
    assert!(app.state.security.editor.is_none());
}

#[test]
fn the_answer_to_a_dialog_closed_is_no_other_dialogs() {
    let mut app = linked(true);
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Username)));
    write(&mut app, AccountField::Name, "alice_2");
    write(&mut app, AccountField::Password, "password");
    assert!(change(input(&mut app, SecurityInput::Submit)).is_some());
    input(&mut app, SecurityInput::Edit(None));
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Password)));
    assert!(
        app.state.security.editor.is_none(),
        "none opens until Discord answered"
    );
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(app.state.security.notice.is_none());
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Password)));
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().editing,
        Some(AccountDialog::Password)
    );
}

#[test]
fn the_apps_address_names_the_account() {
    assert_eq!(
        crate::application::totp_address("ABC", "alice b"),
        "otpauth://totp/Discord:alice%20b?secret=ABC&issuer=Discord"
    );
}

/// What Discord says of the account is read as its pages show, once at a
/// time, and kept; a failure says why.
#[test]
fn the_account_and_its_standing_are_read_as_their_pages_show() {
    let mut app = linked(true);
    assert!(matches!(
        sent(input(&mut app, SecurityInput::LoadAccount)),
        Some(DiscordCommand::AccountInfo)
    ));
    assert!(
        input(&mut app, SecurityInput::LoadAccount).is_empty(),
        "one read at a time"
    );
    let info = AccountInfo {
        email: Some("alice@example.org".into()),
        ..AccountInfo::default()
    };
    app.apply(Event::AccountInfo(Ok(info.clone())));
    assert_eq!(app.state.security.info.value, Some(info));
    assert!(matches!(
        sent(input(&mut app, SecurityInput::LoadStanding)),
        Some(DiscordCommand::Standing)
    ));
    app.apply(Event::Standing(Err(
        "Couldn't read your account status: no".into(),
    )));
    let standing = &app.state.security.standing;
    assert!(standing.value.is_none() && !standing.loading);
    assert!(standing.error.is_some());
}

/// A phone number goes on in three steps: the number, the code texted to
/// it, then the password; done, the account is read again.
#[test]
fn a_phone_number_is_added_with_the_code_texted_then_the_password() {
    let mut app = linked(true);
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Phone)));
    write(&mut app, AccountField::Name, "333 123");
    assert!(
        app.state
            .security
            .editor
            .as_ref()
            .unwrap()
            .problem()
            .is_some(),
        "no country code"
    );
    write(&mut app, AccountField::Name, "+39 333 123 4567");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::SendPhoneCode(phone)) if phone == "+393331234567"
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().step,
        Some(AccountStep::Code)
    );
    write(&mut app, AccountField::Code, "123456");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::VerifyPhone { phone, code }) if phone == "+393331234567" && code == "123456"
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::PhoneToken(
        "t".into(),
    ))));
    write(&mut app, AccountField::Password, "password");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::AddPhone { token, password }) if token == "t" && password == "password"
    ));
    let effects = app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(app.state.security.editor.is_none());
    assert_eq!(
        app.state.security.notice.as_deref(),
        Some("Your phone number was added.")
    );
    assert!(matches!(sent(effects), Some(DiscordCommand::AccountInfo)));
}

/// Disabling or deleting the account takes the password, and once Discord
/// did it, this account signs out (which this account, signed in to no
/// homeserver, has nothing to do for).
#[test]
fn deleting_the_account_takes_the_password_and_signs_out() {
    let mut app = linked(true);
    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::DeleteAccount)),
    );
    assert!(
        input(&mut app, SecurityInput::Submit).is_empty(),
        "no password"
    );
    write(&mut app, AccountField::Password, "password");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::RemoveAccount { delete: true, password }) if password == "password"
    ));
    app.state.sending = Some("dm".into());
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(app.state.security.editor.is_none());
    assert!(
        app.state.security.notice.is_none(),
        "it signs out instead of saying so"
    );
    assert!(
        app.state.sending.is_none(),
        "a message on its way can't hold it up"
    );
}

/// A review is asked for a violation with a reason, and the standing is
/// read again; confirming the age opens Discord's page in the browser.
#[test]
fn a_review_takes_a_reason_and_the_age_check_opens_its_page() {
    let mut app = linked(true);
    app.apply(Event::Standing(Ok(Standing {
        state: StandingState::Limited,
        violations: vec![Violation {
            id: "7".into(),
            description: "Spam".into(),
            server: None,
            explainer: None,
            actions: vec![],
            at: None,
            expires: None,
            appeal: Appeal::InApp,
        }],
    })));
    input(
        &mut app,
        SecurityInput::EditFor(AccountDialog::Review, "7".into()),
    );
    assert!(
        input(&mut app, SecurityInput::Submit).is_empty(),
        "no reason"
    );
    input(&mut app, SecurityInput::Signal(2));
    write(
        &mut app,
        AccountField::Name,
        "It was a joke between friends.",
    );
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::RequestReview { violation, signal: 2, note })
            if violation == "7" && note == "It was a joke between friends."
    ));
    let effects = app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(matches!(sent(effects), Some(DiscordCommand::Standing)));

    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::VerifyAge)),
    );
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::VerifyAge)
    ));
    let effects = app.apply(Event::AccountChanged(Ok(AccountAnswer::Page(
        "https://example.org/age".into(),
    ))));
    assert!(matches!(
        &effects[..],
        [Effect::OpenPage(page)] if page == "https://example.org/age"
    ));
    assert!(app.state.security.editor.is_none());
}

/// An age-restricted channel is gated for an account whose age Discord
/// hasn't confirmed; its Confirm Age starts the check at once, and the
/// window coming back reads the age group again.
#[test]
fn the_age_check_starts_from_a_gated_channel_and_is_read_again_on_return() {
    let mut app = linked(true);
    change_server(&mut app, |server| {
        let memes = server
            .text_channels
            .iter_mut()
            .find(|channel| channel.id == "13")
            .unwrap();
        memes.nsfw = true;
    });
    assert!(app.age_gated("discord:10:13"));
    assert!(!app.age_gated("discord:10:11"), "not age-restricted");

    assert!(matches!(
        change(input(&mut app, SecurityInput::VerifyAge)),
        Some(AccountChange::VerifyAge)
    ));
    assert!(
        app.dispatch(Action::WindowFocused(true))
            .iter()
            .all(|effect| !matches!(
                effect,
                Effect::Backend(Command::Discord(DiscordCommand::AccountInfo))
            )),
        "nothing opened yet"
    );
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Page(
        "https://example.org/age".into(),
    ))));
    assert!(app.state.security.age_check_open);
    app.dispatch(Action::WindowFocused(false));
    let effects = app.dispatch(Action::WindowFocused(true));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Discord(DiscordCommand::AccountInfo))
    )));
    assert!(!app.state.security.age_check_open, "read once");

    // Discord lets the account in: nothing is gated.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.account.as_mut().unwrap().nsfw_allowed = true;
    app.apply(discord_event(snapshot));
    assert!(!app.age_gated("discord:10:13"));
}

/// The Server Boost page's plan card says whether the account's Nitro
/// comes from a Nitro Squad, as READY's premium state gives it.
#[test]
fn a_nitro_squad_is_told_from_the_account() {
    use crate::application::NitroSquad;
    let mut app = linked(true);
    assert_eq!(app.nitro_squad(), None);
    for (role, squad) in [(1, NitroSquad::Owner), (2, NitroSquad::Member)] {
        let mut snapshot =
            backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
        let account = snapshot.account.as_mut().unwrap();
        account.premium_type = 2;
        account.premium_group = role;
        app.apply(discord_event(snapshot));
        assert_eq!(app.nitro_squad(), Some(squad));
        assert_eq!(app.premium_type(), 2);
    }
}

#[test]
fn a_security_key_is_renamed_from_its_name() {
    let mut app = linked(true);
    app.apply(Event::AccountInfo(Ok(AccountInfo {
        keys: vec![crate::chat::SecurityKey {
            id: "k1".into(),
            name: "YubiKey".into(),
            last_used: None,
        }],
        ..AccountInfo::default()
    })));
    input(
        &mut app,
        SecurityInput::EditFor(AccountDialog::RenameKey, "k1".into()),
    );
    let editor = app.state.security.editor.as_ref().unwrap();
    assert_eq!(editor.name, "YubiKey", "it starts from the key's name");
    write(&mut app, AccountField::Name, &"k".repeat(33));
    assert!(
        input(&mut app, SecurityInput::Submit).is_empty(),
        "too long"
    );
    write(&mut app, AccountField::Name, " Desk key ");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::RenameKey { id, name }) if id == "k1" && name == "Desk key"
    ));
    let effects = app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(matches!(sent(effects), Some(DiscordCommand::AccountInfo)));
    assert_eq!(
        app.state.security.notice.as_deref(),
        Some("The security key was renamed.")
    );
}

/// Register a passkey: a name of 1 to 32 characters, sent trimmed; a first
/// key that turns two-factor authentication on shows its backup codes and
/// reads the account again.
#[test]
fn a_passkey_is_added_by_name_and_a_first_one_shows_its_backup_codes() {
    let mut app = linked(true);
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::AddKey)));
    assert!(input(&mut app, SecurityInput::Submit).is_empty(), "no name");
    write(&mut app, AccountField::Name, &"k".repeat(33));
    assert!(
        input(&mut app, SecurityInput::Submit).is_empty(),
        "too long"
    );
    write(&mut app, AccountField::Name, " Laptop ");
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::AddKey(name)) if name == "Laptop"
    ));
    let effects = app.apply(Event::AccountChanged(Ok(AccountAnswer::BackupCodes(vec![
        crate::chat::BackupCode {
            code: "keycode1".into(),
            consumed: false,
        },
    ]))));
    assert!(matches!(sent(effects), Some(DiscordCommand::AccountInfo)));
    let editor = app.state.security.editor.as_ref().unwrap();
    assert_eq!(editor.step, Some(AccountStep::Codes));
    assert_eq!(
        app.state.security.notice.as_deref(),
        Some("Two-factor authentication is on.")
    );
    // A later one just says it was added.
    input(&mut app, SecurityInput::Submit);
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::AddKey)));
    write(&mut app, AccountField::Name, "Phone");
    input(&mut app, SecurityInput::Submit);
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert_eq!(
        app.state.security.notice.as_deref(),
        Some("The passkey was added.")
    );
}

#[test]
fn a_login_is_approved_by_its_qr_codes_link_or_turned_down() {
    let mut app = linked(true);
    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::ApproveLogin)),
    );
    write(&mut app, AccountField::Name, "https://example.org/ra/nope");
    let editor = app.state.security.editor.as_ref().unwrap();
    assert!(editor.problem().is_some(), "not a login link");
    assert!(input(&mut app, SecurityInput::Submit).is_empty());
    write(
        &mut app,
        AccountField::Name,
        "https://discord.com/ra/AbCdEf0123456789xyz",
    );
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::FindLogin(print)) if print == "AbCdEf0123456789xyz"
    ));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::LoginFound(
        "hand".into(),
    ))));
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().step,
        Some(AccountStep::Code),
        "Log in on a new device?"
    );
    assert!(matches!(
        change(input(&mut app, SecurityInput::Submit)),
        Some(AccountChange::AnswerLogin { handshake, approve: true }) if handshake == "hand"
    ));
    let effects = app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(effects.is_empty(), "nothing of the account to read again");
    assert!(app.state.security.editor.is_none());

    // Closed before approving, the login found is turned down.
    input(
        &mut app,
        SecurityInput::Edit(Some(AccountDialog::ApproveLogin)),
    );
    write(
        &mut app,
        AccountField::Name,
        "discord.com/ra/AbCdEf0123456789xyz",
    );
    input(&mut app, SecurityInput::Submit);
    app.apply(Event::AccountChanged(Ok(AccountAnswer::LoginFound(
        "other".into(),
    ))));
    assert!(matches!(
        change(input(&mut app, SecurityInput::Edit(None))),
        Some(AccountChange::AnswerLogin { handshake, approve: false }) if handshake == "other"
    ));
    // Its answer leaves the next dialog as it is.
    input(&mut app, SecurityInput::Edit(Some(AccountDialog::Password)));
    app.apply(Event::AccountChanged(Ok(AccountAnswer::LoginTurnedDown)));
    assert_eq!(
        app.state.security.editor.as_ref().unwrap().editing,
        Some(AccountDialog::Password)
    );
}

/// Discord's new terms, as its `AGREEMENTS` required action asks: agreed
/// to once, the banner's Accept waiting while it goes, and a refusal said
/// in the notice; none asked, there's nothing to agree to.
#[test]
fn the_new_terms_are_agreed_to_once() {
    let mut app = linked(true);
    assert_eq!(app.required_action(), None);
    assert!(app.dispatch(Action::AcceptDiscordAgreements).is_empty());
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    if let Some(account) = snapshot.account.as_mut() {
        account.required_action = Some("AGREEMENTS".into());
    }
    app.apply(discord_event(snapshot));
    assert_eq!(app.required_action(), Some("AGREEMENTS"));
    assert_eq!(
        change(app.dispatch(Action::AcceptDiscordAgreements)),
        Some(AccountChange::AcceptAgreements)
    );
    assert!(app.state.accepting_agreements);
    assert!(
        app.dispatch(Action::AcceptDiscordAgreements).is_empty(),
        "once"
    );
    // A dialog's answers aren't the agreement's, and a login turned down
    // uses up no answer owed.
    app.state.security.answer_owed = true;
    app.apply(Event::AccountChanged(Ok(AccountAnswer::LoginTurnedDown)));
    assert!(app.state.security.answer_owed);
    app.apply(Event::AccountChanged(Ok(AccountAnswer::Done)));
    assert!(!app.state.security.answer_owed);
    assert!(app.state.accepting_agreements);
    app.apply(Event::AgreementsAccepted(Err("Discord is down.".into())));
    assert!(!app.state.accepting_agreements);
    assert_eq!(app.state.notice.as_deref(), Some("Discord is down."));
}
