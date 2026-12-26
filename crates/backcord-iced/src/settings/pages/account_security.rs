//! The Discord account's own settings, as Discord's Account Info and
//! Password & Security pages have them. Account Info: the username, the
//! email (masked until revealed, verified again, or given to claim an
//! account made without one) and the phone number (added with a texted
//! code, or removed), the age group, and disabling or deleting the
//! account. Password & Security: the password, two-factor authentication
//! (security keys, which only Discord's own apps add, an authenticator app
//! turned on with its secret's QR code or off, texted codes, the backup
//! codes). Each change is a dialog, most with the
//! current password. The core keeps what Discord said and the dialogs
//! (`AppState::security`); this is their view and what their controls do.
//! Discord may confirm a change with two-factor authentication first,
//! which its own prompt asks.

use std::time::Duration;

use backcord_core::application::{
    AccountDialog, AccountField, AccountStep, Action, LogOut, REVIEW_NOTE_LENGTH, SecurityInput,
};
use backcord_core::chat::{AccountInfo, AgeGroup};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, operation, row, text},
};

use crate::settings::{Event, Page, Section, Settings};
use crate::{
    app::Message,
    controls::{Kind, action, field},
    ctx::Cx,
    fonts::BOLD,
    form,
    widgets::Pic,
};

/// The dialogs' fields, for focus and the tests.
pub const NAME_FIELD: &str = "account-name";
pub const PASSWORD_FIELD: &str = "account-password";
pub const NEW_PASSWORD_FIELD: &str = "account-new-password";
pub const CONFIRM_FIELD: &str = "account-confirm";
pub const CODE_FIELD: &str = "account-code";

/// How long the username written rests before Discord is asked whether
/// it's taken, as Discord's client waits.
const CHECK_AFTER: Duration = Duration::from_millis(500);

/// What's done on My Account's security, on Devices and in their dialogs.
#[derive(Clone)]
pub enum SecurityEvent {
    ListDevices,
    AskLogOut(Option<LogOut>),
    ConfirmLogOut,
    Edit(Option<AccountDialog>),
    Write(AccountField, String),
    /// The username written, once it rested.
    CheckUsername(String),
    Submit,
    /// Copies the secret or the backup codes.
    Copy(String),
    /// Reads what Discord says of the account, or its standing, again.
    LoadAccount,
    LoadStanding,
    /// Opens a dialog about a security key or a violation, by its id.
    EditFor(AccountDialog, String),
    /// Chooses why a review is asked for.
    Signal(u8),
    /// Shows the email, or the phone number, in full or masked again.
    Reveal {
        email: bool,
    },
    /// Opens a page of Discord's in the browser.
    Link(String),
}

/// Names the event alone: what's typed is a password or a code.
impl std::fmt::Debug for SecurityEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ListDevices => "ListDevices",
            Self::AskLogOut(_) => "AskLogOut",
            Self::ConfirmLogOut => "ConfirmLogOut",
            Self::Edit(_) => "Edit",
            Self::Write(..) => "Write",
            Self::CheckUsername(_) => "CheckUsername",
            Self::Submit => "Submit",
            Self::Copy(_) => "Copy",
            Self::LoadAccount => "LoadAccount",
            Self::LoadStanding => "LoadStanding",
            Self::EditFor(..) => "EditFor",
            Self::Signal(_) => "Signal",
            Self::Reveal { .. } => "Reveal",
            Self::Link(_) => "Link",
        })
    }
}

pub(in crate::settings) fn security(event: SecurityEvent) -> Message {
    Message::Settings(Event::Security(event))
}

impl Settings {
    pub(in crate::settings) fn security_event(
        &mut self,
        event: SecurityEvent,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        let input = match event {
            SecurityEvent::ListDevices => SecurityInput::ListDevices,
            SecurityEvent::AskLogOut(asking) => SecurityInput::AskLogOut(asking),
            SecurityEvent::ConfirmLogOut => SecurityInput::ConfirmLogOut,
            SecurityEvent::Edit(dialog) => {
                cx.dispatch(Action::Security(SecurityInput::Edit(dialog)));
                cx.touch();
                return match dialog {
                    Some(dialog) => operation::focus(first_field(dialog, cx)),
                    None => Task::none(),
                };
            }
            SecurityEvent::Write(field, written) => {
                let check = field == AccountField::Name
                    && cx
                        .state()
                        .security
                        .editor
                        .as_ref()
                        .is_some_and(|editor| editor.editing == Some(AccountDialog::Username));
                let rested = check.then(|| written.clone());
                cx.dispatch(Action::Security(SecurityInput::Write(field, written)));
                return match rested {
                    Some(written) => {
                        crate::after(CHECK_AFTER, security(SecurityEvent::CheckUsername(written)))
                    }
                    None => Task::none(),
                };
            }
            SecurityEvent::CheckUsername(written) => {
                let still = cx
                    .state()
                    .security
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.name == written);
                if !still {
                    return Task::none();
                }
                SecurityInput::CheckUsername
            }
            SecurityEvent::Submit => SecurityInput::Submit,
            // The two-factor key, or the backup codes.
            SecurityEvent::Copy(words) => return crate::copy_secret(words),
            SecurityEvent::LoadAccount => SecurityInput::LoadAccount,
            SecurityEvent::LoadStanding => SecurityInput::LoadStanding,
            SecurityEvent::EditFor(dialog, target) => {
                cx.dispatch(Action::Security(SecurityInput::EditFor(dialog, target)));
                cx.touch();
                return operation::focus(first_field(dialog, cx));
            }
            SecurityEvent::Signal(signal) => SecurityInput::Signal(signal),
            SecurityEvent::Reveal { email } => {
                let shown = if email {
                    &mut self.reveal_email
                } else {
                    &mut self.reveal_phone
                };
                *shown = !*shown;
                return Task::none();
            }
            SecurityEvent::Link(page) => {
                crate::browser::open(&page);
                return Task::none();
            }
        };
        cx.dispatch(Action::Security(input));
        Task::none()
    }
}

/// The field a dialog's first step starts in.
fn first_field(dialog: AccountDialog, cx: &Cx<'_>) -> &'static str {
    let step = cx
        .state()
        .security
        .editor
        .as_ref()
        .and_then(|editor| editor.step);
    match (dialog, step) {
        (
            AccountDialog::Username
            | AccountDialog::Claim
            | AccountDialog::Review
            | AccountDialog::RenameKey
            | AccountDialog::AddKey
            | AccountDialog::ApproveLogin,
            _,
        ) => NAME_FIELD,
        (AccountDialog::Email | AccountDialog::Phone, Some(AccountStep::Details)) => NAME_FIELD,
        (AccountDialog::Email, _) | (AccountDialog::Phone, Some(AccountStep::Code)) => CODE_FIELD,
        _ => PASSWORD_FIELD,
    }
}

/// An email address masked as Discord's settings show it until revealed:
/// the name hidden, the domain kept.
fn masked_email(email: &str) -> String {
    match email.split_once('@') {
        Some((name, domain)) => format!("{}@{domain}", "*".repeat(name.chars().count())),
        None => "*".repeat(email.chars().count()),
    }
}

/// A phone number masked to its last four digits.
fn masked_phone(phone: &str) -> String {
    let count = phone.chars().count();
    phone
        .chars()
        .enumerate()
        .map(|(at, c)| {
            if at + 4 >= count || !c.is_ascii_digit() {
                c
            } else {
                '*'
            }
        })
        .collect()
}

/// A phone number's last four digits, as texted codes' row names it.
fn last_four(phone: &str) -> String {
    let digits: Vec<char> = phone.chars().filter(char::is_ascii_digit).collect();
    digits[digits.len().saturating_sub(4)..].iter().collect()
}

/// Where Discord's pages are, which the account's settings open.
pub(in crate::settings) const DISCORD_WEB: &str = "https://discord.com/app";
const AGE_HELP: &str =
    "https://discord.com/safety/age-assurance-on-discord-vendors-methods-and-your-data";

/// A secret as authenticator apps show it, in groups of four.
fn grouped(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    chars
        .chunks(4)
        .map(|group| group.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

impl<'a> Page<'a> {
    /// Account Info's rows under the account's card, for a Discord
    /// account: what the last change did, the claim and email notices, the
    /// username, email and phone, the age group, and removing the account.
    pub(in crate::settings) fn account_info(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.security;
        let tr = backcord_iced_kit::i18n::tr;
        let edit = |dialog| Some(security(SecurityEvent::Edit(Some(dialog))));
        let button = |label: &'static str, kind, dialog| -> Element<'a, Message> {
            action(theme, tr(label), kind, edit(dialog)).into()
        };
        let mut parts = vec![];
        if let Some(notice) = &shown.notice {
            parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::t(notice.clone()),
            ));
        }
        if let Some(error) = &shown.info.error {
            parts.push(form::beside(
                form::error(theme, backcord_iced_kit::i18n::t(error.clone())),
                action(
                    theme,
                    tr("Try again"),
                    Kind::Plain,
                    Some(security(SecurityEvent::LoadAccount)),
                ),
            ));
        }
        let info = shown.info.value.as_ref();
        if info.is_some_and(|info| !info.claimed()) {
            parts.push(form::group([
                form::heading(theme, tr("UNCLAIMED ACCOUNT")),
                form::note(
                    theme,
                    tr("Please add an email and password to claim your account before it's lost."),
                ),
                form::buttons(vec![button(
                    "Claim Account",
                    Kind::Primary,
                    AccountDialog::Claim,
                )]),
            ]));
        }
        if info.is_some_and(|info| info.bounced) {
            parts.push(form::group([
                form::note(
                    theme,
                    tr("We can't reach your email which could impact access to your account."),
                ),
                form::buttons(vec![button(
                    "Change Email",
                    Kind::Plain,
                    AccountDialog::Email,
                )]),
            ]));
        } else if info.is_some_and(|info| info.email.is_some() && !info.verified) {
            parts.push(form::group([
                form::heading(theme, tr("UNVERIFIED EMAIL")),
                form::note(
                    theme,
                    tr(
                        "Please check your email and follow the instructions to verify your email. If you did not receive an email or if it expired, you can resend one.",
                    ),
                ),
                form::buttons(vec![button(
                    "Resend Verification Email",
                    Kind::Plain,
                    AccountDialog::VerifyEmail,
                )]),
            ]));
        }
        let label = |words: &'static str, value: String| {
            column![
                text(tr(words)).size(12).font(BOLD).color(theme.muted),
                text(value)
                    .size(16)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(2)
        };
        let reveal = |email: bool, revealed: bool| -> Element<'a, Message> {
            action(
                theme,
                if revealed { tr("Hide") } else { tr("Reveal") },
                Kind::Ghost,
                Some(security(SecurityEvent::Reveal { email })),
            )
            .into()
        };
        let me = self.cx.state.discord_user.as_deref().unwrap_or_default();
        // LarpCord: the username, email and phone this computer shows; the
        // email and phone stay while Stream Proof is on, so the real ones
        // never show on stream.
        let larp = crate::larpcord::shown_in(&self.cx.layout.prefs, me);
        let (fake_email, fake_phone) = crate::larpcord::contact(me);
        let username = larp
            .map(|larp| larp.username.trim().to_owned())
            .filter(|username| !username.is_empty())
            .unwrap_or_else(|| self.cx.app.own_username());
        let username = if username.is_empty() {
            self.cx.account.name.clone()
        } else {
            username
        };
        // Not read, with the reason over the rows: it isn't on its way.
        let loading = || {
            if shown.info.error.is_some() {
                tr("Unknown").to_owned()
            } else {
                tr("Loading...").to_owned()
            }
        };
        // Stream Proof's Hide Personal Information: neither may be revealed.
        let streaming = crate::hide_personal::streaming(self.cx);
        let (reveal_email, reveal_phone) = (
            self.s.reveal_email && !streaming,
            self.s.reveal_phone && !streaming,
        );
        let email_row = {
            let mut ends: Vec<Element<'a, Message>> = vec![];
            let value = match info.map(|info| info.email.as_deref()) {
                _ if fake_email.is_some() => fake_email.unwrap_or_default(),
                None => loading(),
                Some(None) => tr("You haven't added an email yet.").to_owned(),
                Some(Some(email)) => {
                    if !streaming {
                        ends.push(reveal(true, reveal_email));
                    }
                    if reveal_email {
                        email.to_owned()
                    } else {
                        masked_email(email)
                    }
                }
            };
            let unclaimed = info.is_some_and(|info| !info.claimed());
            ends.push(if unclaimed {
                button("Add", Kind::Plain, AccountDialog::Claim)
            } else {
                button("Edit", Kind::Plain, AccountDialog::Email)
            });
            form::beside(label("EMAIL", value), row(ends).spacing(8))
        };
        let phone_row = {
            let mut ends: Vec<Element<'a, Message>> = vec![];
            let value = match info.map(|info| info.phone.as_deref()) {
                _ if fake_phone.is_some() => {
                    ends.push(button("Edit", Kind::Plain, AccountDialog::Phone));
                    fake_phone.unwrap_or_default()
                }
                None => loading(),
                Some(None) => {
                    ends.push(button("Add", Kind::Plain, AccountDialog::Phone));
                    tr("You haven't added a phone number yet.").to_owned()
                }
                Some(Some(phone)) => {
                    if !streaming {
                        ends.push(reveal(false, reveal_phone));
                    }
                    ends.push(button("Edit", Kind::Plain, AccountDialog::Phone));
                    ends.push(button("Remove", Kind::Ghost, AccountDialog::RemovePhone));
                    if reveal_phone {
                        phone.to_owned()
                    } else {
                        masked_phone(phone)
                    }
                }
            };
            form::beside(label("PHONE NUMBER", value), row(ends).spacing(8))
        };
        parts.push(form::heading(theme, tr("ACCOUNT")));
        parts.push(form::card(
            theme,
            column![
                form::beside(
                    label("USERNAME", username),
                    button("Edit", Kind::Plain, AccountDialog::Username)
                ),
                email_row,
                phone_row,
            ]
            .spacing(16),
        ));
        parts.extend(self.age_rows());
        parts.push(form::heading(theme, tr("ACCOUNT REMOVAL")));
        parts.push(form::card(
            theme,
            column![
                form::beside(
                    label(
                        "DISABLE YOUR ACCOUNT",
                        tr("Temporarily disable your account.").to_owned()
                    ),
                    button(
                        "Disable Account",
                        Kind::Plain,
                        AccountDialog::DisableAccount
                    )
                ),
                form::beside(
                    label(
                        "CLOSE YOUR ACCOUNT",
                        tr("Permanently close your account.").to_owned()
                    ),
                    button("Delete Account", Kind::Danger, AccountDialog::DeleteAccount)
                ),
            ]
            .spacing(16),
        ));
        parts
    }

    /// The account's age group, as Account Info and Account Status show
    /// it: Adult, Teen or Unconfirmed, whether Discord assigned it, and the
    /// button that opens confirming it in the browser.
    pub(in crate::settings) fn age_rows(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let age = self
            .cx
            .state
            .security
            .info
            .value
            .as_ref()
            .map_or(AgeGroup::Unknown, |info| info.age);
        let (group, said) = match age {
            AgeGroup::Adult => (tr("Adult"), None),
            AgeGroup::AssignedAdult => (tr("Adult"), Some(tr("Assigned by Discord."))),
            AgeGroup::Teen => (tr("Teen"), None),
            AgeGroup::Unconfirmed | AgeGroup::Unknown => (tr("Unconfirmed"), None),
        };
        let mut words = column![
            text(tr("AGE GROUP")).size(12).font(BOLD).color(theme.muted),
            text(group).size(16).color(theme.text),
        ]
        .spacing(2);
        if let Some(said) = said {
            words = words.push(text(said).size(14).color(theme.muted));
        }
        let mut ends: Vec<Element<'a, Message>> = vec![
            action(
                theme,
                tr("Learn more"),
                Kind::Ghost,
                Some(security(SecurityEvent::Link(AGE_HELP.to_owned()))),
            )
            .into(),
        ];
        let verify = match age {
            AgeGroup::Adult => None,
            AgeGroup::Unconfirmed | AgeGroup::Unknown => Some(tr("Confirm Age")),
            AgeGroup::Teen | AgeGroup::AssignedAdult => Some(tr("Update Age")),
        };
        if let Some(verify) = verify {
            ends.push(
                action(
                    theme,
                    verify,
                    Kind::Plain,
                    Some(security(SecurityEvent::Edit(Some(
                        AccountDialog::VerifyAge,
                    )))),
                )
                .into(),
            );
        }
        vec![
            form::heading(theme, tr("AGE GROUP")),
            form::card(
                theme,
                column![
                    form::beside(words, row(ends).spacing(8)),
                    form::note(
                        theme,
                        tr("We use age groups to determine access to certain experiences."),
                    ),
                ]
                .spacing(12),
            ),
        ]
    }

    /// Password & Security: the password, two-factor authentication's
    /// methods and the backup codes, then the devices signed in.
    pub(in crate::settings) fn password_security_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let shown = &self.cx.state.security;
        let tr = backcord_iced_kit::i18n::tr;
        let edit = |dialog| Some(security(SecurityEvent::Edit(Some(dialog))));
        let button = |label: &'static str, kind, dialog| -> Element<'a, Message> {
            action(theme, tr(label), kind, edit(dialog)).into()
        };
        let mut parts = vec![form::title(theme, tr("Password & Security"))];
        if !self.linked() && !self.cx.state.preview {
            parts.push(form::note(
                theme,
                tr("Link a Discord account to see this page."),
            ));
            return form::page(parts);
        }
        if let Some(notice) = &shown.notice {
            parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::t(notice.clone()),
            ));
        }
        if let Some(error) = &shown.info.error {
            parts.push(form::beside(
                form::error(theme, backcord_iced_kit::i18n::t(error.clone())),
                action(
                    theme,
                    tr("Try again"),
                    Kind::Plain,
                    Some(security(SecurityEvent::LoadAccount)),
                ),
            ));
        }
        parts.push(form::group([
            form::heading(theme, tr("PASSWORD")),
            form::buttons(vec![button(
                "Change Password",
                Kind::Primary,
                AccountDialog::Password,
            )]),
        ]));
        parts.push(form::heading(theme, tr("MULTI-FACTOR AUTHENTICATION")));
        let info: Option<&AccountInfo> = shown.info.value.as_ref();
        let on = self.cx.app.two_factor_on();
        // Security keys, which only Discord's own apps add.
        let mut keys = vec![
            form::heading(theme, tr("SECURITY KEYS")),
            form::note(
                theme,
                tr("Use your fingerprint, face, screenlock, or security key when logging in."),
            ),
        ];
        for key in info.map(|info| info.keys.as_slice()).unwrap_or_default() {
            let mut words = column![
                text(if key.name.is_empty() {
                    tr("Security key").to_owned()
                } else {
                    key.name.clone()
                })
                .size(16)
                .color(theme.text)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            ];
            if let Some(used) = key.last_used {
                words = words.push(
                    text(backcord_iced_kit::i18n::t(format!(
                        "Last used {}",
                        backcord_core::clock::profile_day(used / 1000)
                    )))
                    .size(14)
                    .color(theme.muted),
                );
            }
            let ends = row![
                action(
                    theme,
                    tr("Rename"),
                    Kind::Plain,
                    Some(security(SecurityEvent::EditFor(
                        AccountDialog::RenameKey,
                        key.id.clone(),
                    ))),
                ),
                action(
                    theme,
                    tr("Remove"),
                    Kind::Ghost,
                    Some(security(SecurityEvent::EditFor(
                        AccountDialog::RemoveKey,
                        key.id.clone(),
                    ))),
                ),
            ]
            .spacing(8);
            keys.push(form::card(theme, form::beside(words, ends)));
        }
        // Windows makes a new one through its own dialog; elsewhere there
        // is no WebAuthn to ask, so Discord's web app adds it.
        if cfg!(windows) {
            keys.push(form::buttons(vec![button(
                "Register a passkey or security key",
                Kind::Primary,
                AccountDialog::AddKey,
            )]));
        } else {
            keys.push(form::beside(
                form::note(
                    theme,
                    tr("BACKCORD adds passkeys and security keys only on Windows. Here, add one in Discord's web app in your browser; it then works for two-factor authentication everywhere."),
                ),
                action(
                    theme,
                    tr("Open Discord"),
                    Kind::Plain,
                    Some(security(SecurityEvent::Link(DISCORD_WEB.to_owned()))),
                ),
            ));
        }
        parts.push(form::group(keys));
        // The authenticator app.
        let app = if on {
            vec![
                form::heading(theme, tr("AUTHENTICATOR APP")),
                form::note(
                    theme,
                    tr(
                        "Two-factor authentication is on: signing in and changing what Discord protects asks for a code from your authenticator app.",
                    ),
                ),
                form::buttons(vec![button(
                    "Remove 2FA",
                    Kind::Danger,
                    AccountDialog::DisableTwoFactor,
                )]),
            ]
        } else {
            vec![
                form::heading(theme, tr("AUTHENTICATOR APP")),
                form::note(
                    theme,
                    tr(
                        "Two-factor authentication is off. An authenticator app adds a code to your password, so your account stays yours if your password leaks.",
                    ),
                ),
                form::buttons(vec![button(
                    "Enable Authenticator App",
                    Kind::Primary,
                    AccountDialog::EnableTwoFactor,
                )]),
            ]
        };
        parts.push(form::group(app));
        if on {
            // Codes texted to the phone, a backup to the app.
            let mut sms = vec![form::heading(theme, tr("SMS AUTHENTICATION"))];
            match info {
                None if self.cx.state.security.info.error.is_some() => {
                    sms.push(form::note(theme, tr("Unknown")));
                }
                None => sms.push(form::note(theme, tr("Loading..."))),
                Some(info) if info.sms => {
                    let phone = info.phone.as_deref().unwrap_or_default();
                    sms.push(form::beside(
                        form::note(
                            theme,
                            backcord_iced_kit::i18n::t(format!(
                                "Phone number ending in ****{}",
                                last_four(phone)
                            )),
                        ),
                        action(
                            theme,
                            tr("Remove"),
                            Kind::Ghost,
                            edit(AccountDialog::DisableSms),
                        ),
                    ));
                }
                Some(info) if info.email.is_none() => sms.push(form::note(
                    theme,
                    tr("You must add an email to your account to enable SMS authentication."),
                )),
                Some(info) if info.phone.is_none() => sms.push(form::beside(
                    form::note(
                        theme,
                        tr("Add a phone number to your account to enable SMS authentication."),
                    ),
                    action(
                        theme,
                        tr("Account Info"),
                        Kind::Plain,
                        Some(Message::Settings(Event::Open(Section::Account))),
                    ),
                )),
                Some(_) => {
                    sms.push(form::note(
                        theme,
                        tr("Let Discord text a code to your phone when you can't use your authenticator app."),
                    ));
                    sms.push(form::buttons(vec![button(
                        "Enable SMS Authentication",
                        Kind::Plain,
                        AccountDialog::EnableSms,
                    )]));
                }
            }
            parts.push(form::group(sms));
            parts.push(form::group([
                form::heading(theme, tr("BACKUP CODES")),
                form::note(
                    theme,
                    tr(
                        "These codes will allow you to enter your account if you lose your authenticator app. Protect them like you would protect your password. Do not share them with anyone, and keep them somewhere safe.",
                    ),
                ),
                form::buttons(vec![button(
                    "View Backup Codes",
                    Kind::Plain,
                    AccountDialog::BackupCodes,
                )]),
            ]));
        }
        form::page(parts)
    }

    /// The dialog that changes the account, while it's open.
    pub(in crate::settings) fn account_dialog(self) -> Option<Element<'a, Message>> {
        let editor = self.cx.state.security.editor.as_ref()?;
        let (dialog, step) = (editor.editing?, editor.step?);
        let look = self.cx.look;
        let theme = look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let open = !editor.busy;
        let close = security(SecurityEvent::Edit(None));
        let note = |words: &'a str| form::note(theme, words);
        let entry = |id: &'static str,
                     label: &'static str,
                     value: &'a str,
                     secure: bool,
                     field_of: AccountField|
         -> Element<'a, Message> {
            let mut input = field(theme, id, tr(label), value, secure, open)
                .size(16)
                .padding([8, 10]);
            if open {
                input = input
                    .on_input(move |written| security(SecurityEvent::Write(field_of, written)));
                if editor.ready() {
                    input = input.on_submit(security(SecurityEvent::Submit));
                }
            }
            column![
                text(tr(label)).size(12).font(BOLD).color(theme.muted),
                input
            ]
            .spacing(6)
            .into()
        };
        let password = || {
            entry(
                PASSWORD_FIELD,
                "Current Password",
                editor.password.as_str(),
                true,
                AccountField::Password,
            )
        };
        let (title, mut body, done): (&str, Vec<Element<'a, Message>>, &str) = match (dialog, step)
        {
            (AccountDialog::Username, _) => {
                let mut body = vec![
                    note(tr("Enter a new username and your existing password.")),
                    entry(
                        NAME_FIELD,
                        "Username",
                        editor.name.as_str(),
                        false,
                        AccountField::Name,
                    ),
                ];
                let name = editor.name.trim();
                if editor.problem().is_none()
                    && editor
                        .taken
                        .as_ref()
                        .is_some_and(|(asked, taken)| !taken && asked == name)
                {
                    body.push(
                        text(tr("Username is available!"))
                            .size(14)
                            .color(crate::style::good(theme))
                            .into(),
                    );
                }
                body.push(password());
                (tr("Change your username"), body, tr("Done"))
            }
            (AccountDialog::Password, _) => (
                tr("Update your password"),
                vec![
                    note(tr("Enter your current password and a new password.")),
                    password(),
                    entry(
                        NEW_PASSWORD_FIELD,
                        "New Password",
                        editor.new_password.as_str(),
                        true,
                        AccountField::NewPassword,
                    ),
                    entry(
                        CONFIRM_FIELD,
                        "Confirm New Password",
                        editor.confirm.as_str(),
                        true,
                        AccountField::Confirm,
                    ),
                ],
                tr("Done"),
            ),
            (AccountDialog::Email, AccountStep::Code) => (
                tr("Verify email address"),
                vec![
                    note(if editor.busy && editor.code.is_empty() {
                        tr("Discord is emailing a code to your current address...")
                    } else {
                        tr(
                            "Discord emailed a verification code to your current address. Enter it below to change it.",
                        )
                    }),
                    entry(
                        CODE_FIELD,
                        "Verification Code",
                        editor.code.as_str(),
                        false,
                        AccountField::Code,
                    ),
                ],
                tr("Next"),
            ),
            (AccountDialog::Email, _) => (
                tr("Enter an email address"),
                vec![
                    note(tr(
                        "Enter a new email address and your existing password. Discord sends a link to verify it.",
                    )),
                    entry(
                        NAME_FIELD,
                        "Email",
                        editor.name.as_str(),
                        false,
                        AccountField::Name,
                    ),
                    password(),
                ],
                tr("Done"),
            ),
            (AccountDialog::EnableTwoFactor, AccountStep::Password | AccountStep::Details) => (
                tr("Enable two-factor authentication"),
                vec![note(tr("Enter your password to continue.")), password()],
                tr("Continue"),
            ),
            (AccountDialog::EnableTwoFactor, AccountStep::Code) => {
                let address = backcord_core::application::totp_address(
                    &editor.secret,
                    &self.cx.app.own_username(),
                );
                let mut body = vec![note(tr(
                    "Scan the QR code with an authenticator app, such as Google Authenticator or Authy, or enter the key below in it. Then enter the 6-digit code it shows.",
                ))];
                let mut shown = row![].spacing(16).align_y(Alignment::Center);
                if let Some((code, side)) = self.s.qr_code(&address) {
                    shown = shown.push(Pic::square(code, side));
                }
                shown = shown.push(
                    column![
                        text(tr("KEY")).size(12).font(BOLD).color(theme.muted),
                        text(grouped(&editor.secret))
                            .size(14)
                            .font(iced::Font::MONOSPACE)
                            .color(theme.text),
                        action(
                            theme,
                            tr("Copy"),
                            Kind::Plain,
                            Some(security(SecurityEvent::Copy(editor.secret.clone()))),
                        ),
                    ]
                    .spacing(8)
                    .width(Length::Fill),
                );
                body.push(shown.into());
                body.push(entry(
                    CODE_FIELD,
                    "6-digit code",
                    editor.code.as_str(),
                    false,
                    AccountField::Code,
                ));
                (tr("Enable two-factor authentication"), body, tr("Activate"))
            }
            (_, AccountStep::Codes) => {
                let mut list = column![].spacing(4);
                for pair in editor.codes.chunks(2) {
                    let mut line = row![].spacing(24);
                    for code in pair {
                        let (words, ink) = if code.consumed {
                            (
                                backcord_iced_kit::i18n::t(format!("{} (used)", code.code)),
                                theme.faint,
                            )
                        } else {
                            (code.code.clone(), theme.text)
                        };
                        line = line.push(
                            text(words)
                                .size(16)
                                .font(iced::Font::MONOSPACE)
                                .color(ink)
                                .width(Length::Fill),
                        );
                    }
                    list = list.push(line);
                }
                let sunken = theme.sunken;
                let codes: Vec<&str> = editor
                    .codes
                    .iter()
                    .filter(|code| !code.consumed)
                    .map(|code| code.code.as_str())
                    .collect();
                (
                    tr("Backup codes"),
                    vec![
                        note(tr(
                            "Each code signs you in once, if you lose your authenticator app. Keep them somewhere safe: anyone with them can get into your account.",
                        )),
                        container(list)
                            .padding(12)
                            .width(Length::Fill)
                            .style(move |_| crate::style::rounded(sunken, 8))
                            .into(),
                        form::buttons(vec![
                            action(
                                theme,
                                tr("Copy codes"),
                                Kind::Plain,
                                Some(security(SecurityEvent::Copy(codes.join("\n")))),
                            )
                            .into(),
                        ]),
                    ],
                    tr("Done"),
                )
            }
            (AccountDialog::Claim, _) => (
                tr("Claim your account"),
                vec![
                    note(tr("Claim your account by entering an email and password.")),
                    entry(
                        NAME_FIELD,
                        "Email",
                        editor.name.as_str(),
                        false,
                        AccountField::Name,
                    ),
                    entry(
                        NEW_PASSWORD_FIELD,
                        "Password",
                        editor.new_password.as_str(),
                        true,
                        AccountField::NewPassword,
                    ),
                ],
                tr("Claim Account"),
            ),
            (AccountDialog::VerifyEmail, _) => (
                tr("Verify email address"),
                vec![note(tr(
                    "Discord sends a new link to verify your email address. Didn't get the email? Make sure to check your spam folder.",
                ))],
                tr("Resend Verification Email"),
            ),
            (AccountDialog::Phone, AccountStep::Code) => (
                tr("Verify your phone number"),
                vec![
                    note(tr("Enter the 6 digit code we sent to your phone.")),
                    entry(
                        CODE_FIELD,
                        "Verification Code",
                        editor.code.as_str(),
                        false,
                        AccountField::Code,
                    ),
                ],
                tr("Next"),
            ),
            (AccountDialog::Phone, AccountStep::Password) => (
                tr("Verify your phone number"),
                vec![
                    note(tr("Enter your password to confirm changes.")),
                    password(),
                ],
                tr("Done"),
            ),
            (AccountDialog::Phone, _) => (
                tr("Enter a phone number"),
                vec![
                    note(tr(
                        "You will receive a text message with a verification code. Your phone number can be used to verify one Discord account at a time and is only used for verification and login.",
                    )),
                    entry(
                        NAME_FIELD,
                        "Phone Number",
                        editor.name.as_str(),
                        false,
                        AccountField::Name,
                    ),
                ],
                tr("Send"),
            ),
            (AccountDialog::RemovePhone, _) => (
                tr("Remove phone number"),
                vec![
                    note(tr(
                        "Removing your phone number will disable SMS backup for two-factor authentication. Enter your password to confirm changes.",
                    )),
                    password(),
                ],
                tr("Remove"),
            ),
            (AccountDialog::EnableSms, _) => (
                tr("Enable SMS Authentication"),
                vec![
                    note(tr(
                        "Discord can then text a code to your phone when you can't use your authenticator app. Enter your password to confirm changes.",
                    )),
                    password(),
                ],
                tr("Enable"),
            ),
            (AccountDialog::DisableSms, _) => (
                tr("Remove SMS Authentication"),
                vec![
                    note(tr(
                        "This removes the ability to log in with an authentication code through SMS. Are you sure you want to remove this?",
                    )),
                    password(),
                ],
                tr("Remove"),
            ),
            (AccountDialog::RemoveKey, _) => {
                let name = self
                    .cx
                    .state
                    .security
                    .info
                    .value
                    .as_ref()
                    .and_then(|info| info.keys.iter().find(|key| key.id == editor.target))
                    .map(|key| key.name.trim())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(tr("Security key"));
                (
                    tr("Remove security key"),
                    vec![form::note(
                        theme,
                        backcord_iced_kit::i18n::t(format!(
                            "Remove {} from your account? You won't be able to log in with it anymore.",
                            name
                        )),
                    )],
                    tr("Remove"),
                )
            }
            (AccountDialog::AddKey, _) => (
                tr("Register a passkey or security key"),
                vec![
                    note(tr(
                        "Name it so you can tell it apart. Windows then asks you to use Windows Hello, a security key or your phone.",
                    )),
                    entry(
                        NAME_FIELD,
                        "Key Name",
                        editor.name.as_str(),
                        false,
                        AccountField::Name,
                    ),
                ],
                tr("Continue"),
            ),
            (AccountDialog::RenameKey, _) => (
                tr("Rename your security key"),
                vec![entry(
                    NAME_FIELD,
                    "New Key Name",
                    editor.name.as_str(),
                    false,
                    AccountField::Name,
                )],
                tr("Save"),
            ),
            (AccountDialog::ApproveLogin, AccountStep::Code) => (
                tr("Log in on a new device?"),
                vec![note(tr(
                    "Never scan a login QR code from another user, and only approve logins you started.",
                ))],
                tr("Yes, log me in"),
            ),
            (AccountDialog::ApproveLogin, _) => (
                tr("Approve a Login"),
                vec![
                    note(tr(
                        "Paste the link from the QR code shown on the device you're logging in to.",
                    )),
                    entry(
                        NAME_FIELD,
                        "QR code link",
                        editor.name.as_str(),
                        false,
                        AccountField::Name,
                    ),
                ]
                .into_iter()
                .chain(crate::look_more::qr_buttons(self.cx))
                .chain([note(tr(
                    "Never scan a login QR code from another user, and only approve logins you started.",
                ))])
                .collect(),
                tr("Continue"),
            ),
            (AccountDialog::Review, _) => {
                let signals = [
                    (0, "I didn't violate the policy"),
                    (1, "The policy is too strict or unfair"),
                    (2, "I don't agree with the penalty"),
                    (3, "Something else"),
                ];
                let mut choices = column![].spacing(6);
                for (signal, words) in signals {
                    let chosen = editor.signal == Some(signal);
                    choices = choices.push(
                        action(
                            theme,
                            tr(words),
                            if chosen { Kind::Primary } else { Kind::Plain },
                            open.then(|| security(SecurityEvent::Signal(signal))),
                        )
                        .wide(36.0),
                    );
                }
                (
                    tr("Request a review"),
                    vec![
                        note(tr("Why are you asking for a review?")),
                        choices.into(),
                        entry(
                            NAME_FIELD,
                            "What would you like us to know?",
                            editor.name.as_str(),
                            false,
                            AccountField::Name,
                        ),
                        text(format!(
                            "{}/{REVIEW_NOTE_LENGTH}",
                            editor.name.chars().count()
                        ))
                        .size(12)
                        .color(theme.muted)
                        .into(),
                        note(tr(
                            "Your request will be sent to our team. Violations will stay on your account until they expire or are removed after review.",
                        )),
                    ],
                    tr("Submit"),
                )
            }
            (AccountDialog::VerifyAge, _) => (
                tr("Confirm age group"),
                vec![note(tr(
                    "Discord confirms your age group with a partner, on a page that opens in your browser.",
                ))],
                tr("Continue"),
            ),
            (AccountDialog::DisableAccount, _) => (
                tr("Disable account"),
                vec![
                    note(tr(
                        "Are you sure that you want to disable your account? This will immediately log you out and make your account inaccessible to anyone.",
                    )),
                    password(),
                ],
                tr("Disable Account"),
            ),
            (AccountDialog::DeleteAccount, _) => (
                tr("Delete account"),
                vec![
                    note(tr(
                        "Are you sure that you want to delete your account? This will immediately log you out of your account and you will not be able to log in again.",
                    )),
                    password(),
                ],
                tr("Delete Account"),
            ),
            (AccountDialog::DisableTwoFactor, _) => (
                tr("Remove 2FA"),
                vec![note(tr(
                    "Your account will be less safe without two-factor authentication. Discord asks for a code from your authenticator app first.",
                ))],
                tr("Remove 2FA"),
            ),
            (AccountDialog::BackupCodes, AccountStep::Password) => (
                tr("View backup codes"),
                vec![
                    note(tr(
                        "Enter your password. Discord then emails you a key that shows your backup codes.",
                    )),
                    password(),
                ],
                tr("Send Key"),
            ),
            (AccountDialog::BackupCodes, _) => (
                tr("View backup codes"),
                vec![
                    note(tr("Enter the key Discord emailed you.")),
                    entry(
                        CODE_FIELD,
                        "Key",
                        editor.code.as_str(),
                        false,
                        AccountField::Code,
                    ),
                ],
                tr("View Codes"),
            ),
        };
        if let Some(problem) = editor.problem() {
            body.push(form::error(theme, tr(problem)).width(Length::Fill).into());
        }
        if let Some(error) = &editor.error {
            body.push(
                form::error(theme, backcord_iced_kit::i18n::t(error.clone()))
                    .width(Length::Fill)
                    .into(),
            );
        }
        let finished = step == AccountStep::Codes;
        let kind = if matches!(
            dialog,
            AccountDialog::DisableTwoFactor
                | AccountDialog::RemovePhone
                | AccountDialog::DisableSms
                | AccountDialog::RemoveKey
                | AccountDialog::DisableAccount
                | AccountDialog::DeleteAccount
        ) {
            Kind::Danger
        } else {
            Kind::Primary
        };
        let mut buttons: Vec<Element<'a, Message>> = vec![];
        if !finished {
            buttons.push(
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Ghost,
                    open.then(|| close.clone()),
                )
                .into(),
            );
        }
        let ready = finished || editor.ready();
        buttons.push(
            action(
                theme,
                if editor.busy { tr("Saving...") } else { done },
                kind,
                ready.then(|| security(SecurityEvent::Submit)),
            )
            .into(),
        );
        let mut parts = vec![look.dialog_head(title, close.clone())];
        parts.extend(body);
        parts.push(backcord_iced_kit::dialog::buttons(buttons));
        let width = (look.window.width - 48.0).min(backcord_iced_kit::dialog::CONFIRM_WIDTH + 40.0);
        Some(look.framed(parts, width, if open { close } else { Message::Nothing }))
    }
}
