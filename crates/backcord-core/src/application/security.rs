//! The Discord account's settings, as Discord's Account Info, Password &
//! Security and Account Status pages have them: what Discord says of the
//! account (its email, phone, age group, security keys) and of its standing
//! and violations, each read as its page shows; the devices signed in to
//! the account, each signed out after asking, or all but this one; and
//! dialogs that claim the account, change the username, the password, the
//! email address or the phone number, turn two-factor authentication with
//! an authenticator app or texted codes on or off, remove a security key,
//! show the backup codes, ask for a violation's review, start confirming
//! the age, and disable or delete the account. Passwords and codes typed
//! live here only while their dialog is open. See "Account security" in
//! docs/discord/README.md.

use super::*;
use crate::chat::{
    AccountAnswer, AccountChange, AccountInfo, AgeGroup, Appeal, BackupCode, Device, SecurityKey,
    Standing, StandingState, Violation,
};

/// The shortest and longest password Discord takes.
pub const PASSWORD_LENGTH: std::ops::RangeInclusive<usize> = 8..=72;
/// The longest note a review request takes.
pub const REVIEW_NOTE_LENGTH: usize = 1000;
/// The longest name a security key takes.
pub const KEY_NAME_LENGTH: usize = 32;
/// The shortest and longest username Discord takes.
pub const USERNAME_LENGTH: std::ops::RangeInclusive<usize> = 2..=32;

/// The devices signed in to the account, as the Devices page shows them.
#[derive(Clone, Debug, Default)]
pub struct Devices {
    /// Those Discord listed, this one first; none until listed.
    pub list: Option<Vec<Device>>,
    pub loading: bool,
    pub error: Option<String>,
    /// Signing out being asked about, before it's confirmed.
    pub asking: Option<LogOut>,
    /// Waiting for Discord to sign them out.
    pub busy: bool,
}

/// What signing out signs out: one device by its session's hash, or every
/// one but this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogOut {
    One(String),
    Others,
}

/// The dialogs that change the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    Username,
    Password,
    Email,
    EnableTwoFactor,
    DisableTwoFactor,
    BackupCodes,
    /// An account made without an email gets one, and a password.
    Claim,
    /// Sends the link that verifies the email again.
    VerifyEmail,
    /// Adds or changes the phone number: the number, the code texted to
    /// it, then the password.
    Phone,
    RemovePhone,
    EnableSms,
    DisableSms,
    /// Adds a passkey or security key, named, through Windows' dialog.
    AddKey,
    /// Removes the security key [`AccountEditor::target`] names.
    RemoveKey,
    /// Renames the security key [`AccountEditor::target`] names.
    RenameKey,
    /// Approves a login another device's QR code started, by the link the
    /// code carries pasted: the link, then whether it's this account's
    /// login to approve (`Step::Code`).
    ApproveLogin,
    /// Asks Discord to review the violation [`AccountEditor::target`]
    /// names.
    Review,
    /// Opens confirming the age group in the browser.
    VerifyAge,
    DisableAccount,
    DeleteAccount,
}

impl Dialog {
    /// Whether what it changes shows in what Discord says of the account,
    /// which is read again once it's done.
    fn changes_info(self) -> bool {
        !matches!(
            self,
            Self::Review
                | Self::VerifyAge
                | Self::DisableAccount
                | Self::DeleteAccount
                | Self::ApproveLogin
        )
    }
}

/// Where a dialog is: asking the password first, a code (emailed, or the
/// authenticator app's), what's changed, or showing the backup codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Password,
    Code,
    Details,
    Codes,
}

/// A field of a dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The new username, or the new email address.
    Name,
    Password,
    NewPassword,
    Confirm,
    Code,
}

/// A dialog that changes the account, while it's open.
#[derive(Clone, Default)]
pub struct AccountEditor {
    pub editing: Option<Dialog>,
    pub step: Option<Step>,
    /// The new username or email address, as written.
    pub name: String,
    pub password: String,
    pub new_password: String,
    pub confirm: String,
    pub code: String,
    /// The authenticator app's secret, once the password is checked.
    pub secret: String,
    /// The token the emailed code gave, or the nonce that shows the backup
    /// codes.
    token: Option<String>,
    pub codes: Vec<BackupCode>,
    /// Whether another account has the username written, once Discord
    /// said, and for which.
    pub taken: Option<(String, bool)>,
    /// The security key or violation the dialog is about, by its id.
    pub target: String,
    /// Why a review is asked for: Discord's appeal signal, once chosen.
    pub signal: Option<u8>,
    pub busy: bool,
    pub error: Option<String>,
}

impl std::fmt::Debug for AccountEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountEditor")
            .field("editing", &self.editing)
            .field("step", &self.step)
            .field("busy", &self.busy)
            .finish_non_exhaustive()
    }
}

impl AccountEditor {
    /// Why what's written can't be sent yet, if it can't, as Discord's
    /// client says before sending; none when it's empty.
    pub fn problem(&self) -> Option<&'static str> {
        let editing = self.editing?;
        match (editing, self.step?) {
            (Dialog::Username, Step::Details) => {
                let name = self.name.trim();
                if !name.is_empty() && !USERNAME_LENGTH.contains(&name.chars().count()) {
                    Some("Must be between 2 and 32 in length.")
                } else if name.chars().any(|c| {
                    !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
                }) {
                    Some(
                        "Usernames can only use lowercase letters, numbers, underscores and periods.",
                    )
                } else if self
                    .taken
                    .as_ref()
                    .is_some_and(|(asked, taken)| *taken && asked == name)
                {
                    Some(
                        "Username is unavailable. Try adding numbers, letters, underscores _ , or periods.",
                    )
                } else {
                    None
                }
            }
            (Dialog::Password, Step::Details) => {
                if !self.new_password.is_empty()
                    && !PASSWORD_LENGTH.contains(&self.new_password.chars().count())
                {
                    Some("Must be between 8 and 72 in length.")
                } else if !self.confirm.is_empty() && self.confirm != self.new_password {
                    Some("Passwords do not match!")
                } else {
                    None
                }
            }
            (Dialog::Email, Step::Details) => {
                (!well_formed_email(&self.name)).then_some("Not a well formed email address.")
            }
            (Dialog::Claim, Step::Details) => {
                if !well_formed_email(&self.name) {
                    Some("Not a well formed email address.")
                } else if !self.new_password.is_empty()
                    && !PASSWORD_LENGTH.contains(&self.new_password.chars().count())
                {
                    Some("Must be between 8 and 72 in length.")
                } else {
                    None
                }
            }
            (Dialog::Phone, Step::Details) => {
                let number = phone_number(&self.name);
                let digits = number.len().saturating_sub(1);
                (!self.name.trim().is_empty()
                    && !(number.starts_with('+')
                        && (8..=15).contains(&digits)
                        && number[1..].bytes().all(|byte| byte.is_ascii_digit())))
                .then_some("Enter the number with its country code, such as +39 333 123 4567.")
            }
            (Dialog::Review, Step::Details) => (self.name.chars().count() > REVIEW_NOTE_LENGTH)
                .then_some("Must be 1000 or fewer in length."),
            (Dialog::RenameKey | Dialog::AddKey, Step::Details) => {
                (self.name.trim().chars().count() > KEY_NAME_LENGTH)
                    .then_some("Must be between 1 and 32 in length.")
            }
            (Dialog::ApproveLogin, Step::Details) => {
                (!self.name.trim().is_empty() && login_fingerprint(&self.name).is_none()).then_some(
                    "That isn't a login QR code's link. It looks like discord.com/ra/ and a code.",
                )
            }
            _ => None,
        }
    }

    /// Whether the step can be sent now.
    pub fn ready(&self) -> bool {
        let (Some(editing), Some(step)) = (self.editing, self.step) else {
            return false;
        };
        if self.busy || self.problem().is_some() {
            return false;
        }
        let digits = |code: &str| {
            let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
            code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit())
        };
        match (editing, step) {
            (_, Step::Password) => !self.password.is_empty(),
            (Dialog::Username, Step::Details) => {
                !self.name.trim().is_empty() && !self.password.is_empty()
            }
            (Dialog::Password, Step::Details) => {
                !self.password.is_empty()
                    && !self.new_password.is_empty()
                    && self.confirm == self.new_password
            }
            (Dialog::Email, Step::Details) => {
                !self.name.trim().is_empty() && !self.password.is_empty()
            }
            (Dialog::Email, Step::Code) => !self.code.trim().is_empty(),
            (Dialog::EnableTwoFactor, Step::Code) => digits(&self.code),
            (Dialog::BackupCodes, Step::Code) => !self.code.trim().is_empty(),
            (Dialog::DisableTwoFactor, Step::Details) => true,
            (Dialog::Claim, Step::Details) => {
                !self.name.trim().is_empty() && !self.new_password.is_empty()
            }
            (Dialog::Phone, Step::Details) => !self.name.trim().is_empty(),
            (Dialog::Phone, Step::Code) => !self.code.trim().is_empty(),
            (Dialog::Review, Step::Details) => self.signal.is_some(),
            (Dialog::RenameKey | Dialog::AddKey, Step::Details) => !self.name.trim().is_empty(),
            (Dialog::ApproveLogin, Step::Details) => login_fingerprint(&self.name).is_some(),
            (Dialog::ApproveLogin, Step::Code) => self.token.is_some(),
            (Dialog::RemoveKey | Dialog::VerifyAge | Dialog::VerifyEmail, Step::Details) => true,
            _ => false,
        }
    }

    /// The change the step sends.
    fn change(&self) -> Option<AccountChange> {
        Some(match (self.editing?, self.step?) {
            (Dialog::Username, Step::Details) => AccountChange::Username {
                username: self.name.trim().to_owned(),
                password: self.password.clone(),
            },
            (Dialog::Password, Step::Details) => AccountChange::Password {
                current: self.password.clone(),
                new: self.new_password.clone(),
            },
            (Dialog::Email, Step::Code) => AccountChange::VerifyEmailCode(self.code.clone()),
            (Dialog::Email, Step::Details) => AccountChange::Email {
                email: self.name.trim().to_owned(),
                password: self.password.clone(),
                token: self.token.clone(),
            },
            (Dialog::EnableTwoFactor, Step::Password) => {
                AccountChange::CheckTotpPassword(self.password.clone())
            }
            (Dialog::EnableTwoFactor, Step::Code) => AccountChange::EnableTotp {
                password: self.password.clone(),
                secret: self.secret.clone(),
                code: self.code.clone(),
            },
            (Dialog::DisableTwoFactor, Step::Details) => AccountChange::DisableTotp,
            (Dialog::BackupCodes, Step::Password) => {
                AccountChange::BackupCodesChallenge(self.password.clone())
            }
            (Dialog::BackupCodes, Step::Code) => AccountChange::BackupCodes {
                key: self.code.clone(),
                nonce: self.token.clone()?,
            },
            (Dialog::Claim, Step::Details) => AccountChange::Claim {
                email: self.name.trim().to_owned(),
                password: self.new_password.clone(),
            },
            (Dialog::VerifyEmail, Step::Details) => AccountChange::ResendVerification,
            (Dialog::Phone, Step::Details) => {
                AccountChange::SendPhoneCode(phone_number(&self.name))
            }
            (Dialog::Phone, Step::Code) => AccountChange::VerifyPhone {
                phone: phone_number(&self.name),
                code: self.code.clone(),
            },
            (Dialog::Phone, Step::Password) => AccountChange::AddPhone {
                token: self.token.clone()?,
                password: self.password.clone(),
            },
            (Dialog::RemovePhone, Step::Password) => {
                AccountChange::RemovePhone(self.password.clone())
            }
            (Dialog::EnableSms | Dialog::DisableSms, Step::Password) => AccountChange::Sms {
                on: self.editing? == Dialog::EnableSms,
                password: self.password.clone(),
            },
            (Dialog::AddKey, Step::Details) => AccountChange::AddKey(self.name.trim().to_owned()),
            (Dialog::RemoveKey, Step::Details) => AccountChange::RemoveKey(self.target.clone()),
            (Dialog::RenameKey, Step::Details) => AccountChange::RenameKey {
                id: self.target.clone(),
                name: self.name.trim().to_owned(),
            },
            (Dialog::ApproveLogin, Step::Details) => {
                AccountChange::FindLogin(login_fingerprint(&self.name)?.to_owned())
            }
            (Dialog::ApproveLogin, Step::Code) => AccountChange::AnswerLogin {
                handshake: self.token.clone()?,
                approve: true,
            },
            (Dialog::DisableAccount | Dialog::DeleteAccount, Step::Password) => {
                AccountChange::RemoveAccount {
                    delete: self.editing? == Dialog::DeleteAccount,
                    password: self.password.clone(),
                }
            }
            (Dialog::Review, Step::Details) => AccountChange::RequestReview {
                violation: self.target.clone(),
                signal: self.signal?,
                note: self.name.clone(),
            },
            (Dialog::VerifyAge, Step::Details) => AccountChange::VerifyAge,
            _ => return None,
        })
    }
}

/// The fingerprint in a login QR code's link, as Approve a Login takes it
/// pasted.
fn login_fingerprint(link: &str) -> Option<&str> {
    #[cfg(feature = "discord")]
    return backcord_discord::remote_auth::fingerprint(link);
    #[cfg(not(feature = "discord"))]
    {
        let _ = link;
        None
    }
}

/// A phone number as Discord takes it: what was written without its
/// spaces, dashes, dots and brackets.
fn phone_number(written: &str) -> String {
    written
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '.' | '(' | ')'))
        .collect()
}

/// What a page reads from Discord as it shows: none until read, and why
/// the last read failed.
#[derive(Clone, Debug)]
pub struct Loaded<T> {
    pub value: Option<T>,
    pub loading: bool,
    pub error: Option<String>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Self {
            value: None,
            loading: false,
            error: None,
        }
    }
}

impl<T> Loaded<T> {
    /// Whether a read should be asked for: none is under way.
    pub(super) fn start(&mut self) -> bool {
        self.error = None;
        !std::mem::replace(&mut self.loading, true)
    }

    pub(super) fn finish(&mut self, result: Result<T, String>) {
        self.loading = false;
        match result {
            Ok(value) => {
                self.value = Some(value);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// No answer can come any more: a read under way fails, or another
    /// would never start.
    pub(super) fn stopped(&mut self) {
        if self.loading {
            self.finish(Err(STOPPED.into()));
        }
    }
}

/// The account's settings as Account Info, Password & Security and Account
/// Status show them.
#[derive(Clone, Debug, Default)]
pub struct Security {
    /// What Discord says of the account: its email, phone, age group and
    /// security keys.
    pub info: Loaded<AccountInfo>,
    /// Its standing and violations.
    pub standing: Loaded<Standing>,
    pub devices: Devices,
    /// The dialog open, if one is.
    pub editor: Option<AccountEditor>,
    /// What the last change did, said under the account's card.
    pub notice: Option<String>,
    /// A dialog closed while Discord answered it: that answer is still to
    /// come, and is no other dialog's.
    pub(super) answer_owed: bool,
    /// Discord's age check opened in the browser: the window coming back
    /// to the front reads the age group again.
    pub age_check_open: bool,
}

/// Something done on My Account's security or on Devices.
pub enum SecurityInput {
    /// The Devices page showed: its list is asked for again.
    ListDevices,
    /// Asks before signing a device out, or all but this one; none stops
    /// asking.
    AskLogOut(Option<LogOut>),
    ConfirmLogOut,
    /// Opens a dialog, or with none closes the one open.
    Edit(Option<Dialog>),
    Write(Field, String),
    /// The username written stopped changing: Discord is asked whether
    /// it's taken.
    CheckUsername,
    /// Sends the dialog's step.
    Submit,
    /// Account Info or Password & Security showed: what Discord says of
    /// the account is read again.
    LoadAccount,
    /// Account Status showed: the standing is read again.
    LoadStanding,
    /// Opens a dialog about a security key or a violation, by its id.
    EditFor(Dialog, String),
    /// Chooses why a review is asked for: Discord's appeal signal.
    Signal(u8),
    /// Starts Discord's age check at once, as Confirm Age's dialog does
    /// when sent: an age-restricted channel's notice asks it.
    VerifyAge,
}

/// The address an authenticator app's QR code carries for `secret`, named
/// for the account as Discord's client names it.
pub fn totp_address(secret: &str, username: &str) -> String {
    let name: String = username
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'_' | b'-' => {
                char::from(byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect();
    format!("otpauth://totp/Discord:{name}?secret={secret}&issuer=Discord")
}

/// The devices of the preview, which signs them out without Discord.
fn preview_devices() -> Vec<Device> {
    let device = |id: &str, os: &str, platform: &str, location: Option<&str>, current| Device {
        id: id.to_owned(),
        os: Some(os.to_owned()),
        platform: Some(platform.to_owned()),
        location: location.map(str::to_owned),
        // 2026-11-20 at 08:30 UTC.
        last_used: Some(1_795_163_400_000),
        current,
    };
    vec![
        device("this", "Linux", "BACKCORD", Some("Rome, Italy"), true),
        device(
            "phone",
            "Android",
            "Discord Android",
            Some("Milan, Italy"),
            false,
        ),
        device("browser", "Windows", "Chrome", None, false),
    ]
}

/// What the preview says of its Discord account.
fn preview_info() -> AccountInfo {
    AccountInfo {
        email: Some("preview@example.org".into()),
        phone: Some("+390612345678".into()),
        verified: true,
        bounced: false,
        sms: false,
        age: AgeGroup::AssignedAdult,
        keys: vec![SecurityKey {
            id: "key".into(),
            name: "YubiKey".into(),
            // 2026-11-20 at 08:30 UTC.
            last_used: Some(1_795_163_400_000),
        }],
    }
}

/// The preview's standing: limited by a warning still counting, with an
/// older one expired.
fn preview_standing() -> Standing {
    let violation = |id: &str, description: &str, at: u64, expires: u64, appeal| Violation {
        id: id.to_owned(),
        description: description.to_owned(),
        server: None,
        explainer: Some("https://discord.com/safety/360043709612-our-policies".into()),
        actions: vec!["You can't send messages for a day.".into()],
        at: Some(at),
        expires: Some(expires),
        appeal,
    };
    Standing {
        state: StandingState::Limited,
        violations: vec![
            violation(
                "active",
                "Spam",
                1_795_163_400_000,
                4_102_444_800_000,
                Appeal::InApp,
            ),
            violation(
                "expired",
                "Harassment",
                1_700_000_000_000,
                1_710_000_000_000,
                Appeal::No,
            ),
        ],
    }
}

impl Application {
    /// Whether the Discord account has two-factor authentication on.
    pub fn two_factor_on(&self) -> bool {
        #[cfg(feature = "discord")]
        return self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .is_some_and(|account| account.mfa_enabled);
        #[cfg(not(feature = "discord"))]
        false
    }

    /// The Discord account's username, for its authenticator app's entry.
    pub fn own_username(&self) -> String {
        #[cfg(feature = "discord")]
        return self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .map(|account| account.username.clone())
            .unwrap_or_default();
        #[cfg(not(feature = "discord"))]
        String::new()
    }

    /// What Discord asks of the account before it may go on using Discord,
    /// as READY's `required_action` names it ([`REQUIRED_AGREEMENTS`] and
    /// the `REQUIRE_` ones), none once done.
    pub fn required_action(&self) -> Option<&str> {
        #[cfg(feature = "discord")]
        let ready = self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .and_then(|account| account.required_action.as_deref());
        #[cfg(not(feature = "discord"))]
        let ready = None;
        // A password Discord wants changed, as it said on signing in.
        ready.or_else(|| {
            self.state
                .update_password
                .then_some(crate::application::REQUIRED_PASSWORD)
        })
    }

    /// Whether the Discord account has an email address, verified or not.
    pub fn has_email(&self) -> bool {
        #[cfg(feature = "discord")]
        return self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .is_some_and(|account| account.has_email);
        #[cfg(not(feature = "discord"))]
        false
    }

    /// Whether the Discord account's email address is verified, so changing
    /// it starts with a code Discord emails there.
    fn email_verified(&self) -> bool {
        #[cfg(feature = "discord")]
        return self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .is_some_and(|account| account.email_verified);
        #[cfg(not(feature = "discord"))]
        false
    }

    /// This device's session's hash, as READY gave it.
    fn own_session(&self) -> Option<String> {
        #[cfg(feature = "discord")]
        return self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .and_then(|account| account.auth_session.clone());
        #[cfg(not(feature = "discord"))]
        None
    }

    pub(super) fn security_input(&mut self, input: SecurityInput) -> Vec<Effect> {
        match input {
            SecurityInput::ListDevices => self.list_devices(),
            SecurityInput::AskLogOut(asking) => {
                let devices = &mut self.state.security.devices;
                if !devices.busy {
                    devices.asking = asking;
                    devices.error = None;
                }
                vec![]
            }
            SecurityInput::ConfirmLogOut => self.log_out_devices(),
            SecurityInput::Edit(editing) => self.edit_account(editing),
            SecurityInput::Write(field, text) => {
                if let Some(editor) = self.state.security.editor.as_mut().filter(|e| !e.busy) {
                    let slot = match field {
                        Field::Name => &mut editor.name,
                        Field::Password => &mut editor.password,
                        Field::NewPassword => &mut editor.new_password,
                        Field::Confirm => &mut editor.confirm,
                        Field::Code => &mut editor.code,
                    };
                    *slot = text;
                    editor.error = None;
                }
                vec![]
            }
            SecurityInput::CheckUsername => {
                let Some(editor) = self
                    .state
                    .security
                    .editor
                    .as_ref()
                    .filter(|editor| editor.editing == Some(Dialog::Username))
                else {
                    return vec![];
                };
                let name = editor.name.trim();
                let asked = editor
                    .taken
                    .as_ref()
                    .is_some_and(|(asked, _)| asked == name);
                if self.state.preview
                    || asked
                    || !USERNAME_LENGTH.contains(&name.chars().count())
                    || editor.problem().is_some()
                {
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::CheckUsername(name.to_owned()),
                ))]
            }
            SecurityInput::Submit => self.submit_account(),
            SecurityInput::LoadAccount => self.load_account(),
            SecurityInput::VerifyAge => {
                let mut effects = self.edit_account(Some(Dialog::VerifyAge));
                effects.extend(self.submit_account());
                effects
            }
            SecurityInput::LoadStanding => self.load_standing(),
            SecurityInput::EditFor(dialog, target) => {
                let effects = self.edit_account(Some(dialog));
                // Renaming starts from the key's name.
                let name = self
                    .state
                    .security
                    .info
                    .value
                    .as_ref()
                    .and_then(|info| info.keys.iter().find(|key| key.id == target))
                    .filter(|_| dialog == Dialog::RenameKey)
                    .map(|key| key.name.clone());
                if let Some(editor) = self.state.security.editor.as_mut()
                    && editor.editing == Some(dialog)
                {
                    editor.target = target;
                    if let Some(name) = name {
                        editor.name = name;
                    }
                }
                effects
            }
            SecurityInput::Signal(signal) => {
                if let Some(editor) = self.state.security.editor.as_mut().filter(|e| !e.busy) {
                    editor.signal = Some(signal);
                    editor.error = None;
                }
                vec![]
            }
        }
    }

    /// Reads what Discord says of the account again; the preview has its
    /// own.
    fn load_account(&mut self) -> Vec<Effect> {
        let info = &mut self.state.security.info;
        if self.state.preview {
            info.value.get_or_insert_with(preview_info);
            return vec![];
        }
        if !info.start() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::AccountInfo,
        ))]
    }

    /// The window came back to the front after Discord's age check opened
    /// in the browser: what Discord says of the account is read again, so
    /// the age group shows as the check left it.
    pub(super) fn age_check_returned(&mut self, focused: bool) -> Vec<Effect> {
        if !focused || !std::mem::take(&mut self.state.security.age_check_open) {
            return vec![];
        }
        self.load_account()
    }

    /// Reads the account's standing again; the preview has its own.
    fn load_standing(&mut self) -> Vec<Effect> {
        let standing = &mut self.state.security.standing;
        if self.state.preview {
            standing.value.get_or_insert_with(preview_standing);
            return vec![];
        }
        if !standing.start() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Standing))]
    }

    pub(super) fn account_read(&mut self, result: Result<AccountInfo, String>) {
        self.state.security.info.finish(result);
    }

    pub(super) fn standing_read(&mut self, result: Result<Standing, String>) {
        self.state.security.standing.finish(result);
    }

    /// Asks Discord for the devices again, as the page shows; the preview
    /// lists its own.
    fn list_devices(&mut self) -> Vec<Effect> {
        let devices = &mut self.state.security.devices;
        devices.error = None;
        if self.state.preview {
            if devices.list.is_none() {
                devices.list = Some(preview_devices());
            }
            return vec![];
        }
        if devices.loading {
            return vec![];
        }
        devices.loading = true;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Devices))]
    }

    fn log_out_devices(&mut self) -> Vec<Effect> {
        let devices = &mut self.state.security.devices;
        let Some(asking) = devices.asking.clone().filter(|_| !devices.busy) else {
            return vec![];
        };
        let list = devices.list.as_deref().unwrap_or_default();
        let hashes: Vec<String> = match &asking {
            LogOut::One(hash) => vec![hash.clone()],
            LogOut::Others => list
                .iter()
                .filter(|device| !device.current)
                .map(|device| device.id.clone())
                .collect(),
        };
        // Discord takes up to 64 at a time.
        let hashes: Vec<String> = hashes.into_iter().take(64).collect();
        if hashes.is_empty() {
            devices.asking = None;
            return vec![];
        }
        if self.state.preview {
            devices.asking = None;
            if let Some(list) = devices.list.as_mut() {
                list.retain(|device| !hashes.contains(&device.id));
            }
            return vec![];
        }
        devices.busy = true;
        devices.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::LogOutDevices(hashes),
        ))]
    }

    pub(super) fn devices_listed(&mut self, result: Result<Vec<Device>, String>) {
        let own = self.own_session();
        let devices = &mut self.state.security.devices;
        devices.loading = false;
        match result {
            Ok(mut list) => {
                for device in &mut list {
                    device.current = own.as_deref() == Some(device.id.as_str());
                }
                // This one first, as Discord's page shows it apart.
                list.sort_by_key(|device| !device.current);
                devices.list = Some(list);
                devices.error = None;
            }
            Err(error) => devices.error = Some(error),
        }
    }

    pub(super) fn devices_logged_out(&mut self, hashes: Vec<String>, result: Result<(), String>) {
        let devices = &mut self.state.security.devices;
        devices.busy = false;
        match result {
            Ok(()) => {
                devices.asking = None;
                if let Some(list) = devices.list.as_mut() {
                    list.retain(|device| !hashes.contains(&device.id));
                }
            }
            Err(error) => devices.error = Some(error),
        }
    }

    /// Opens a dialog at its first step: a verified email starts with the
    /// code Discord emails it, sent at once. Closing forgets what was
    /// written, even while Discord answers (as Settings close), whose
    /// answer then changes nothing; another opens only once it's answered.
    fn edit_account(&mut self, editing: Option<Dialog>) -> Vec<Effect> {
        let security = &mut self.state.security;
        let Some(editing) = editing else {
            let closed = security.editor.take();
            if closed.as_ref().is_some_and(|editor| editor.busy) {
                security.answer_owed = true;
            }
            // A login found and not approved is turned down, as Discord's
            // "Not me, start over" does.
            let found = closed
                .filter(|editor| editor.editing == Some(Dialog::ApproveLogin))
                .and_then(|editor| editor.token);
            return found
                .map(|handshake| {
                    Effect::Backend(Command::Discord(DiscordCommand::ChangeAccount(
                        AccountChange::AnswerLogin {
                            handshake,
                            approve: false,
                        },
                    )))
                })
                .into_iter()
                .collect();
        };
        if security.answer_owed || security.editor.as_ref().is_some_and(|editor| editor.busy) {
            return vec![];
        }
        let verified = self.email_verified();
        let step = match editing {
            Dialog::Username
            | Dialog::Password
            | Dialog::DisableTwoFactor
            | Dialog::Claim
            | Dialog::VerifyEmail
            | Dialog::Phone
            | Dialog::AddKey
            | Dialog::RemoveKey
            | Dialog::RenameKey
            | Dialog::ApproveLogin
            | Dialog::Review
            | Dialog::VerifyAge => Step::Details,
            Dialog::Email if verified => Step::Code,
            Dialog::Email => Step::Details,
            Dialog::EnableTwoFactor
            | Dialog::BackupCodes
            | Dialog::RemovePhone
            | Dialog::EnableSms
            | Dialog::DisableSms
            | Dialog::DisableAccount
            | Dialog::DeleteAccount => Step::Password,
        };
        let mut editor = AccountEditor {
            editing: Some(editing),
            step: Some(step),
            ..AccountEditor::default()
        };
        let mut effects = vec![];
        if editing == Dialog::Email && verified && !self.state.preview {
            editor.busy = true;
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::ChangeAccount(AccountChange::SendEmailCode),
            )));
        }
        let security = &mut self.state.security;
        security.editor = Some(editor);
        security.notice = None;
        effects
    }

    fn submit_account(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(editor) = self.state.security.editor.as_mut() else {
            return vec![];
        };
        if editor.step == Some(Step::Codes) {
            self.state.security.editor = None;
            return vec![];
        }
        if !editor.ready() {
            return vec![];
        }
        let Some(change) = editor.change() else {
            return vec![];
        };
        if preview {
            editor.error = Some("The preview can't change a Discord account.".into());
            return vec![];
        }
        editor.busy = true;
        editor.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ChangeAccount(change),
        ))]
    }

    pub(super) fn username_checked(&mut self, username: String, taken: Result<bool, String>) {
        if let (Some(editor), Ok(taken)) = (self.state.security.editor.as_mut(), taken)
            && editor.editing == Some(Dialog::Username)
        {
            editor.taken = Some((username, taken));
        }
    }

    /// Discord's answer to agreeing to its new terms: once taken, its
    /// USER_REQUIRED_ACTION_UPDATE ends the banner.
    pub(super) fn agreements_accepted(&mut self, result: Result<(), String>) {
        self.state.accepting_agreements = false;
        if let Err(error) = result {
            self.state.notice = Some(error);
        }
    }

    /// What Discord answered a dialog's step with: the next step, or the
    /// dialog closes with what changed said under the account's card, and
    /// what Discord says of the account is read again. A disabled or
    /// deleted account signs out; a page to go on in opens in the browser.
    pub(super) fn account_changed(&mut self, result: Result<AccountAnswer, String>) -> Vec<Effect> {
        // A login turned down as its dialog closed: another dialog's own
        // answer, or one owed, is still to come.
        if matches!(result, Ok(AccountAnswer::LoginTurnedDown)) {
            return vec![];
        }
        let security = &mut self.state.security;
        // The answer to a dialog closed before it came.
        if std::mem::take(&mut security.answer_owed) {
            return vec![];
        }
        let Some(editor) = security.editor.as_mut() else {
            return vec![];
        };
        editor.busy = false;
        let answer = match result {
            Ok(answer) => answer,
            Err(error) => {
                editor.error = Some(error);
                return vec![];
            }
        };
        let (editing, step) = (editor.editing, editor.step);
        match (editing, step, answer) {
            // The email with the code to change the address went.
            (Some(Dialog::Email), Some(Step::Code), AccountAnswer::Done) => {}
            (Some(Dialog::Email), Some(Step::Code), AccountAnswer::EmailToken(token)) => {
                editor.token = Some(token);
                editor.code.clear();
                editor.step = Some(Step::Details);
            }
            // The code went to the phone.
            (Some(Dialog::Phone), Some(Step::Details), AccountAnswer::Done) => {
                editor.code.clear();
                editor.step = Some(Step::Code);
            }
            (Some(Dialog::Phone), Some(Step::Code), AccountAnswer::PhoneToken(token)) => {
                editor.token = Some(token);
                editor.step = Some(Step::Password);
            }
            (Some(Dialog::EnableTwoFactor), _, AccountAnswer::PasswordChecked { secret }) => {
                editor.secret = secret;
                editor.step = Some(Step::Code);
            }
            (Some(Dialog::ApproveLogin), _, AccountAnswer::LoginFound(handshake)) => {
                editor.token = Some(handshake);
                editor.step = Some(Step::Code);
            }
            (Some(Dialog::BackupCodes), _, AccountAnswer::BackupNonce(nonce)) => {
                editor.token = Some(nonce);
                editor.step = Some(Step::Code);
            }
            (Some(editing), _, AccountAnswer::BackupCodes(codes)) => {
                // What was typed goes; the codes stay until it closes.
                editor.password.clear();
                editor.code.clear();
                editor.secret.clear();
                editor.token = None;
                editor.codes = codes;
                editor.step = Some(Step::Codes);
                if matches!(editing, Dialog::EnableTwoFactor | Dialog::AddKey) {
                    security.notice = Some("Two-factor authentication is on.".into());
                    security.info.value = None;
                    return self.load_account();
                }
            }
            (Some(_), _, AccountAnswer::Page(page)) => {
                security.editor = None;
                security.age_check_open = true;
                security.notice = Some(
                    "Discord's age check opened in your browser. Your age group changes once it's done."
                        .into(),
                );
                return vec![Effect::OpenPage(page)];
            }
            (Some(Dialog::DisableAccount | Dialog::DeleteAccount), _, AccountAnswer::Done) => {
                security.editor = None;
                // A message on its way can't hold up signing out: its
                // account is gone.
                self.state.sending = None;
                self.state.saving.clear();
                return self.logout();
            }
            (Some(editing), _, AccountAnswer::Done) => {
                security.editor = None;
                security.notice = done_notice(editing).map(str::to_owned);
                // A new password signed every other device out.
                if editing == Dialog::Password {
                    security.devices.list = None;
                    self.state.update_password = false;
                }
                if editing == Dialog::Review {
                    return self.load_standing();
                }
                if editing.changes_info() {
                    return self.load_account();
                }
            }
            _ => {}
        }
        vec![]
    }
}

/// Whether `written` is blank, which isn't a problem yet, or looks like an
/// email address.
fn well_formed_email(written: &str) -> bool {
    let email = written.trim();
    email.is_empty()
        || email
            .split_once('@')
            .is_some_and(|(user, host)| !user.is_empty() && host.contains('.'))
}

/// What the account's card says once a dialog's change is done.
fn done_notice(editing: Dialog) -> Option<&'static str> {
    Some(match editing {
        Dialog::Username => "Your username changed.",
        Dialog::Password => "Your password changed. Your other devices were signed out.",
        Dialog::Email => "Your email changed. Discord sends a link to verify the new address.",
        Dialog::DisableTwoFactor => "Two-factor authentication is off.",
        Dialog::Claim => "Your account is claimed. Discord sends a link to verify your email.",
        Dialog::VerifyEmail => "Discord sent the verification link again. Check your email.",
        Dialog::Phone => "Your phone number was added.",
        Dialog::RemovePhone => "Your phone number was removed.",
        Dialog::EnableSms => "SMS authentication is on.",
        Dialog::DisableSms => "SMS authentication is off.",
        Dialog::AddKey => "The passkey was added.",
        Dialog::RemoveKey => "The security key was removed.",
        Dialog::RenameKey => "The security key was renamed.",
        Dialog::ApproveLogin => "The login was approved. The other device is signing in.",
        Dialog::Review => "Your review request was sent.",
        Dialog::EnableTwoFactor
        | Dialog::BackupCodes
        | Dialog::VerifyAge
        | Dialog::DisableAccount
        | Dialog::DeleteAccount => return None,
    })
}
