//! Signing in: a centred card on the theme's ground. A build without
//! Matrix links Discord on a card laid out as Discord's own: an email or
//! phone number and a password (with the two-factor code after, when the
//! account has one), under "or" a pasted token, and beside them the QR code
//! Discord's phone app scans, and Register's form for a new account
//! (`register`); Discord's captcha opens in the browser when it asks for
//! one, and the local preview sits under the card. A build with Matrix signs in with a
//! homeserver, Matrix ID and password, and offers the saved session again;
//! once in, the verify banner stays over the conversation until the device
//! is verified. Everything goes to the core.

use crate::widgets::scroll_view;
use backcord_core::application::{Action, AppState, DiscordLink, QrLink, Recover};
use iced::{
    Alignment, Color, Element, Length, Padding, Task,
    widget::{Space, column, container, operation, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action, bar, field},
    ctx::{Ctx, Cx},
    fonts::BOLD,
    pictures::Icon,
    style::{card_shadow, fill, rounded},
    theme::Theme,
    widgets::Pic,
};

/// The fields, for focus and the tests.
pub const HOMESERVER: &str = "sign-in-homeserver";
pub const USERNAME: &str = "sign-in-username";
pub const PASSWORD: &str = "sign-in-password";
pub const TOKEN: &str = "sign-in-token";
pub const RECOVERY: &str = "sign-in-recovery";
pub const MFA: &str = "sign-in-mfa";

pub(crate) mod recover;
pub(crate) mod register;

/// What the sign-in screen holds as it's filled in.
pub struct SignIn {
    pub homeserver: String,
    pub username: String,
    pub password: String,
    /// The pasted Discord token, and whether its field is open: kept
    /// outside the linking's phases, so a token Discord refused stays to
    /// fix.
    pub token: String,
    pub token_open: bool,
    /// The password's field shows its text, and the two-factor code typed.
    pub show_password: bool,
    pub show_token: bool,
    pub mfa: String,
    /// The link, code or email typed on a recovery screen, the new password
    /// typed there, and the suspended account's review request: the violation
    /// it's for, why (the appeal signal) and the note.
    pub recover: String,
    pub new_password: String,
    pub review: Option<String>,
    pub signal: Option<u8>,
    pub note: String,
    /// The review was sent and Discord's answer is awaited: the form stays
    /// until it's taken, so a refusal leaves the reason and note to send
    /// again.
    pub review_sent: bool,
    /// A Matrix recovery key, in the verify banner.
    pub recovery: String,
    /// A saved session can be tried again: worked out while the screen
    /// shows, as finding out reads the disk or the credential store.
    pub restore_available: bool,
    /// Whether a portable BACKCORD's folder has an account whose login isn't
    /// on this PC: looked up once, as the screen first shows.
    pub elsewhere: Option<bool>,
    /// The QR code shown, the address it carries, and its side in pixels.
    pub code: Option<(String, iced::advanced::image::Handle, f32)>,
    /// The window opened on a saved account that's being restored: until
    /// it's in, or it fails, the window shows only the core's notice
    /// ("Connecting to Discord..."), not the card, whose text at its own
    /// sizes would stay in the renderer's glyph cache for nothing.
    pub starting: bool,
    /// Which of Discord's loading tips the start-up screen shows
    /// (`loading_tips`), chosen as the window opens.
    pub tip: u64,
    /// The core's reset last taken in (`AppState::reset_version`).
    reset: u64,
    /// The reset after which the saved accounts were last asked for, so
    /// the credential store is read once each time the screen comes.
    pub accounts_for: Option<u64>,
    /// The screen comes for a signed-out account whose email or phone number
    /// is typed: its password takes the keys.
    expected: bool,
    /// The register form, while it takes the card's place.
    pub register: Option<register::Form>,
    /// Log In found the email or phone number, or the password, empty:
    /// each says "This field is required" until typed in, as Discord's.
    pub missing: (bool, bool),
    /// The linking's phase last taken in ([`phase`]), so the field a new
    /// phase asks for takes the keys once.
    phase: u8,
    /// "Can't log in? Reset everything" was pressed: what it deletes shows,
    /// to confirm or cancel; and why it couldn't be asked, if it couldn't.
    pub wipe_confirm: bool,
    pub wipe_failed: Option<String>,
}

impl Default for SignIn {
    fn default() -> Self {
        Self {
            homeserver: "https://matrix.org".into(),
            username: String::new(),
            password: String::new(),
            token: String::new(),
            token_open: false,
            show_password: false,
            show_token: false,
            mfa: String::new(),
            recover: String::new(),
            new_password: String::new(),
            review: None,
            signal: None,
            note: String::new(),
            review_sent: false,
            recovery: String::new(),
            restore_available: false,
            elsewhere: None,
            code: None,
            starting: false,
            tip: 0,
            reset: 0,
            accounts_for: None,
            expected: false,
            register: None,
            missing: (false, false),
            phase: 0,
            wipe_confirm: false,
            wipe_failed: None,
        }
    }
}

impl std::fmt::Debug for SignIn {
    /// Without the password, token or recovery key a log line could keep.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SignIn")
            .field("homeserver", &self.homeserver)
            .field("username", &self.username)
            .field("token_open", &self.token_open)
            .field("restore_available", &self.restore_available)
            .field("starting", &self.starting)
            .finish_non_exhaustive()
    }
}

/// Lets go of a secret typed in, its bytes overwritten first so the freed
/// memory doesn't keep it.
pub fn forget(secret: &mut String) {
    let mut bytes = std::mem::take(secret).into_bytes();
    bytes.fill(0);
}

/// What's done on the sign-in screen and the verify banner.
#[derive(Clone)]
pub enum Event {
    Homeserver(String),
    Username(String),
    Password(String),
    Login,
    /// Discord: sign in with the email or phone and password, show or hide
    /// the password, type and send the two-factor code.
    DiscordLogin,
    TogglePassword,
    ToggleToken,
    Mfa(String),
    LinkMfa,
    /// Have Discord text the two-factor code instead; back from it to the
    /// app's or a backup code.
    MfaSms,
    MfaApp,
    /// Restore the account found disabled or scheduled for deletion.
    RestoreAccount,
    /// Sign in with a passkey: the two-factor step's, or with none.
    Passkey,
    /// Leave the code, captcha or two-factor step for the form.
    Back,
    Restore,
    Preview,
    /// Discord: show the code (or a new one), open the token's field,
    /// write the token, link with it, open the captcha again.
    ShowCode,
    /// "Not you? Start over": a new code in place of one scanned.
    NewCode,
    OpenToken,
    Token(String),
    LinkToken,
    OpenCaptcha,
    /// Copies the captcha page's address, for a browser that didn't open.
    CopyCaptcha,
    /// Matrix's verify banner.
    Recovery(String),
    Recover,
    RefreshTrust,
    /// Sign in again with a saved account's kept login, by its id.
    UseSaved(String),
    /// An account Discord signed out, by its id: its email address or
    /// phone number goes in the form, the password to type; or it's
    /// forgotten, off the list.
    SignInAgain(String),
    ForgetSignedOut(String),
    /// Discord's register form, on the card; Discord's page for a new
    /// account in the browser; back to signing in. A field of the form
    /// typed in, the terms ticked, the password shown, the form sent.
    Register,
    RegisterBrowser,
    RegisterLeave,
    RegisterText(register::Field, String),
    RegisterConsent,
    RegisterTogglePassword,
    RegisterSend,
    /// Discord's recovery screens: forgotten password; a link from one of
    /// its emails; the link, code or email typed and the new password typed;
    /// send them; text the code again.
    Forgot,
    OpenLink,
    RecoverText(String),
    RecoverPassword(String),
    RecoverStep,
    Resend,
    /// A link from one of Discord's emails handed to BACKCORD, which waits
    /// on the recovery screens until the person goes on.
    EmailLink(String),
    /// A password reset's two-factor step: use a method, or list them.
    ResetMethod(backcord_core::chat::MfaMethod),
    ResetMethods,
    /// The suspended account's review: open a violation's form, choose why,
    /// write the note, send it. A page of Discord's, in the browser.
    ReviewOpen(String),
    ReviewSignal(u8),
    ReviewNote(String),
    ReviewSend,
    Help(String),
    /// "Can't log in? Reset everything": show what it deletes, take it
    /// back, or reset and start again.
    WipeAsk,
    WipeCancel,
    Wipe,
}

impl std::fmt::Debug for Event {
    /// The secrets typed in show as their kind only.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Event::Homeserver(text) => return write!(formatter, "Homeserver({text:?})"),
            Event::Username(text) => return write!(formatter, "Username({text:?})"),
            Event::Password(_) => "Password(..)",
            Event::Login => "Login",
            Event::DiscordLogin => "DiscordLogin",
            Event::TogglePassword => "TogglePassword",
            Event::ToggleToken => "ToggleToken",
            Event::Mfa(_) => "Mfa(..)",
            Event::LinkMfa => "LinkMfa",
            Event::MfaSms => "MfaSms",
            Event::RestoreAccount => "RestoreAccount",
            Event::Passkey => "Passkey",
            Event::Back => "Back",
            Event::Restore => "Restore",
            Event::Preview => "Preview",
            Event::ShowCode => "ShowCode",
            Event::NewCode => "NewCode",
            Event::MfaApp => "MfaApp",
            Event::OpenToken => "OpenToken",
            Event::Token(_) => "Token(..)",
            Event::LinkToken => "LinkToken",
            Event::OpenCaptcha => "OpenCaptcha",
            Event::CopyCaptcha => "CopyCaptcha",
            Event::Recovery(_) => "Recovery(..)",
            Event::Recover => "Recover",
            Event::RefreshTrust => "RefreshTrust",
            Event::UseSaved(id) => return write!(formatter, "UseSaved({id:?})"),
            Event::SignInAgain(id) => return write!(formatter, "SignInAgain({id:?})"),
            Event::ForgetSignedOut(id) => return write!(formatter, "ForgetSignedOut({id:?})"),
            Event::Register => "Register",
            Event::RegisterBrowser => "RegisterBrowser",
            Event::RegisterLeave => "RegisterLeave",
            Event::RegisterText(register::Field::Password, _) => "RegisterText(Password, ..)",
            Event::RegisterText(field, text) => {
                return write!(formatter, "RegisterText({field:?}, {text:?})");
            }
            Event::RegisterConsent => "RegisterConsent",
            Event::RegisterTogglePassword => "RegisterTogglePassword",
            Event::RegisterSend => "RegisterSend",
            Event::Forgot => "Forgot",
            Event::OpenLink => "OpenLink",
            Event::RecoverText(_) => "RecoverText(..)",
            Event::RecoverPassword(_) => "RecoverPassword(..)",
            Event::RecoverStep => "RecoverStep",
            Event::Resend => "Resend",
            Event::ResetMethod(_) => "ResetMethod(..)",
            Event::ResetMethods => "ResetMethods",
            Event::EmailLink(_) => "EmailLink(..)",
            Event::ReviewOpen(_) => "ReviewOpen(..)",
            Event::ReviewSignal(_) => "ReviewSignal(..)",
            Event::ReviewNote(_) => "ReviewNote(..)",
            Event::ReviewSend => "ReviewSend",
            Event::Help(_) => "Help(..)",
            Event::WipeAsk => "WipeAsk",
            Event::WipeCancel => "WipeCancel",
            Event::Wipe => "Wipe",
        };
        formatter.write_str(name)
    }
}

/// Which phase of the linking shows, for [`SignIn::sync`] to tell a new
/// one: none, the form's failure, the two-factor step, a recovery screen,
/// its new password's, or another.
fn phase(link: Option<&DiscordLink>) -> u8 {
    match link {
        None => 0,
        Some(DiscordLink::Failed(_)) => 1,
        Some(DiscordLink::Mfa { .. }) => 2,
        Some(DiscordLink::Recover(Recover::NewPassword { .. })) => 5,
        Some(DiscordLink::Location { .. } | DiscordLink::Recover(_)) => 3,
        Some(_) => 4,
    }
}

/// Whether the sign-in card should show a code now, as Discord's login
/// page starts one as it opens: the card shows its QR side (wide enough,
/// no step or register form in its place) and no code's linking is under
/// way or has failed.
pub fn wants_code(sign_in: &SignIn, state: &AppState, width: f32) -> bool {
    shows_code(sign_in, state, width)
        && !state.busy
        && state.discord_qr.is_none()
        && matches!(state.discord_link, None | Some(DiscordLink::Failed(_)))
}

/// Whether the sign-in card has its QR side in sight: a build without
/// Matrix, no account, wide enough, the form on the card (as it is, or
/// signing in) rather than a step or the register form. Out of sight, the
/// code's linking stops.
pub fn shows_code(sign_in: &SignIn, state: &AppState, width: f32) -> bool {
    !MATRIX
        && state.may_link_discord()
        && state.account.is_none()
        && !sign_in.starting
        && sign_in.register.is_none()
        && matches!(
            state.discord_link,
            None | Some(DiscordLink::Failed(_) | DiscordLink::Checking)
        )
        && width >= QR_FROM
}

/// Whether this build signs in with Matrix; one without links Discord.
pub const MATRIX: bool = cfg!(feature = "matrix");

/// Whether the window shows the workspace: signed in, or previewing.
pub fn workspace(app: &App) -> bool {
    let state = app.client.state();
    state.preview || state.account.is_some()
}

impl SignIn {
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        let busy = cx.state().busy;
        let forgot = matches!(event, Event::Forgot);
        match event {
            Event::Homeserver(text) => self.homeserver = text,
            Event::Username(text) => {
                self.missing.0 = false;
                self.username = text;
            }
            Event::Password(text) => {
                self.missing.1 = false;
                self.password = text;
            }
            Event::Login => {
                let form = &*self;
                cx.dispatch(Action::Login {
                    homeserver: form.homeserver.clone(),
                    username: form.username.clone(),
                    password: form.password.clone(),
                });
                // The password goes once it's on its way.
                if !busy && cx.state().busy {
                    forget(&mut self.password);
                }
                return Task::none();
            }
            Event::DiscordLogin => {
                // An empty field says so, as Discord's, and takes the keys.
                self.missing = (self.username.trim().is_empty(), self.password.is_empty());
                match self.missing {
                    (true, _) => return operation::focus(USERNAME),
                    (_, true) => return operation::focus(PASSWORD),
                    _ => {}
                }
                cx.dispatch(Action::LinkDiscordPassword {
                    login: self.username.trim().to_owned(),
                    password: self.password.clone(),
                });
                // The password stays typed until the account is in, so a
                // sign-in that failed on the way (the network, a captcha
                // closed) is tried again without typing it again.
                return Task::none();
            }
            Event::TogglePassword => self.show_password = !self.show_password,
            Event::ToggleToken => self.show_token = !self.show_token,
            Event::Mfa(text) => self.mfa = text,
            Event::LinkMfa => {
                // An empty code says the field is required.
                cx.dispatch(Action::LinkDiscordMfa(self.mfa.clone()));
                forget(&mut self.mfa);
                return Task::none();
            }
            Event::MfaSms => {
                forget(&mut self.mfa);
                cx.dispatch(Action::LinkDiscordMfaSms);
                return Task::none();
            }
            Event::MfaApp => {
                forget(&mut self.mfa);
                cx.dispatch(Action::LinkDiscordMfaApp);
                return operation::focus(MFA);
            }
            Event::RestoreAccount => {
                cx.dispatch(Action::RestoreDiscordAccount);
                return Task::none();
            }
            Event::Passkey => {
                forget(&mut self.mfa);
                cx.dispatch(Action::LinkDiscordPasskey);
                return Task::none();
            }
            Event::Back => {
                forget(&mut self.mfa);
                self.forget_recovery();
                cx.dispatch(Action::CancelDiscordLink);
                return Task::none();
            }
            Event::Restore => {
                cx.dispatch(Action::Restore);
                return Task::none();
            }
            Event::Preview => {
                cx.dispatch(Action::Preview);
                return Task::none();
            }
            Event::ShowCode => {
                cx.dispatch(Action::LinkDiscord);
                return Task::none();
            }
            Event::NewCode => {
                cx.dispatch(Action::RestartDiscordQr);
                return Task::none();
            }
            Event::OpenToken => {
                self.token_open = true;
                return operation::focus(TOKEN);
            }
            Event::Token(text) => self.token = text,
            Event::LinkToken => {
                // The core turns away an empty token.
                cx.dispatch(Action::LinkDiscordToken(self.token.clone()));
                return Task::none();
            }
            Event::OpenCaptcha => {
                cx.dispatch(Action::OpenDiscordCaptcha);
                return Task::none();
            }
            // Where no window or browser opened (a default browser that
            // isn't set, a policy that blocks it), the address goes into
            // one by hand: the page is served on this PC until it's solved.
            Event::CopyCaptcha => {
                let state = cx.state();
                let page = match (&state.discord_link, &state.discord_qr) {
                    (Some(DiscordLink::Captcha(page)), _) | (_, Some(QrLink::Captcha(page))) => {
                        page.clone()
                    }
                    _ => return Task::none(),
                };
                return iced::clipboard::write(page);
            }
            Event::Recovery(text) => self.recovery = text,
            Event::Recover => {
                cx.dispatch(Action::Recover(self.recovery.clone()));
                if !busy && cx.state().busy {
                    forget(&mut self.recovery);
                }
                return Task::none();
            }
            Event::RefreshTrust => {
                cx.dispatch(Action::RefreshTrust);
                return Task::none();
            }
            Event::UseSaved(id) => {
                cx.dispatch(Action::UseSavedAccount(id));
                return Task::none();
            }
            Event::SignInAgain(id) => {
                let typed = cx
                    .state()
                    .signed_out_accounts
                    .iter()
                    .find(|account| account.id == id)
                    .and_then(|account| account.sign_in_name.clone());
                forget(&mut self.password);
                self.missing = (false, false);
                return match typed {
                    Some(typed) => {
                        self.username = typed;
                        operation::focus(PASSWORD)
                    }
                    // Not the account's pressed before this one.
                    None => {
                        self.username.clear();
                        operation::focus(USERNAME)
                    }
                };
            }
            Event::ForgetSignedOut(id) => {
                cx.request(crate::ctx::Request::AccountForgotten(id.clone()));
                cx.dispatch(Action::ForgetAccount(id));
                return Task::none();
            }
            // The sign-in's mistakes stay with it, and the last form's
            // with that form.
            Event::Register => {
                self.register = Some(register::Form::default());
                self.leave_failure(cx);
                cx.dispatch(Action::ResetRegistration);
                return operation::focus(register::EMAIL);
            }
            Event::RegisterBrowser => crate::browser::open(REGISTER_PAGE),
            Event::RegisterLeave => {
                if let Some(mut form) = self.register.take() {
                    form.forget();
                }
                self.leave_failure(cx);
                cx.dispatch(Action::ResetRegistration);
                return operation::focus(USERNAME);
            }
            Event::RegisterText(which, words) => {
                if let Some(form) = &mut self.register {
                    if which == register::Field::Username {
                        cx.dispatch(Action::CheckUsername(words.clone()));
                    }
                    form.set(which, words);
                }
            }
            Event::RegisterConsent => {
                if let Some(form) = &mut self.register {
                    form.consent = !form.consent;
                }
            }
            Event::RegisterTogglePassword => {
                if let Some(form) = &mut self.register {
                    form.show_password = !form.show_password;
                }
            }
            // The form stays as typed, so a field Discord refused is
            // fixed without typing the rest again.
            Event::RegisterSend => {
                if let Some(form) = &self.register {
                    cx.dispatch(Action::RegisterDiscord(form.account()));
                }
            }
            Event::Forgot | Event::OpenLink => {
                self.forget_recovery();
                // Discord's form takes the email or phone number already
                // typed.
                if forgot {
                    self.recover = self.username.trim().to_owned();
                }
                cx.dispatch(Action::OpenDiscordRecover(forgot));
                return operation::focus(recover::TEXT);
            }
            Event::RecoverText(text) => self.recover = text,
            Event::RecoverPassword(text) => self.new_password = text,
            Event::RecoverStep => {
                cx.dispatch(Action::DiscordStep {
                    text: self.recover.clone(),
                    password: self.new_password.clone(),
                });
                // What was typed goes once it's on its way: the next phase
                // asks for its own.
                if matches!(cx.state().discord_link, Some(DiscordLink::Checking)) {
                    self.forget_recovery();
                }
                return Task::none();
            }
            Event::Resend => {
                cx.dispatch(Action::DiscordResend);
                return Task::none();
            }
            Event::ResetMethod(method) => {
                forget(&mut self.recover);
                cx.dispatch(Action::ResetMfaMethod(method));
                return operation::focus(recover::TEXT);
            }
            Event::EmailLink(link) => {
                self.forget_recovery();
                cx.dispatch(Action::OpenDiscordRecover(false));
                // Any page can hand BACKCORD such a link: it waits in its
                // field, with what it does, until the person goes on.
                if matches!(
                    cx.state().discord_link,
                    Some(DiscordLink::Recover(Recover::Link { .. }))
                ) {
                    self.recover = link;
                }
                return operation::focus(recover::TEXT);
            }
            Event::ResetMethods => {
                forget(&mut self.recover);
                cx.dispatch(Action::ResetMfaMethods);
                return Task::none();
            }
            Event::ReviewOpen(id) => {
                self.review = Some(id);
                self.signal = None;
                self.note.clear();
                self.review_sent = false;
                return operation::focus(recover::NOTE);
            }
            Event::ReviewSignal(signal) => self.signal = Some(signal),
            Event::ReviewNote(mut text) => {
                // Discord takes so many characters: more aren't typed,
                // rather than the whole review refused without a word.
                if let Some((end, _)) = text
                    .char_indices()
                    .nth(backcord_core::application::REVIEW_NOTE_LENGTH)
                {
                    text.truncate(end);
                }
                self.note = text;
            }
            Event::ReviewSend => {
                if let (Some(violation), Some(signal)) = (self.review.clone(), self.signal)
                    && !self.review_sent
                {
                    cx.dispatch(Action::DiscordReview {
                        violation,
                        signal,
                        note: self.note.clone(),
                    });
                    // The core clears the answer it's waiting for; one it
                    // refused at once leaves nothing waiting.
                    self.review_sent = matches!(
                        &cx.state().discord_link,
                        Some(DiscordLink::Suspended(suspension))
                            if suspension.notice.is_none() && suspension.error.is_none()
                    );
                }
                return Task::none();
            }
            Event::Help(page) => crate::browser::open(&page),
            Event::WipeAsk => {
                self.wipe_confirm = true;
                self.wipe_failed = None;
            }
            Event::WipeCancel => {
                self.wipe_confirm = false;
                self.wipe_failed = None;
            }
            Event::Wipe => {
                let asked = backcord_core::data_root()
                    .ok_or_else(|| anyhow::anyhow!("BACKCORD has no data folder"))
                    .and_then(backcord_core::ask_reset);
                match asked {
                    Ok(()) => {
                        tracing::info!("resetting everything from the sign-in screen: restarting");
                        cx.request(crate::ctx::Request::Restart);
                    }
                    Err(error) => {
                        tracing::warn!(error = format!("{error:#}"), "could not reset everything");
                        self.wipe_failed = Some(format!("{error:#}"));
                    }
                }
            }
        }
        Task::none()
    }

    /// The screen is about to show for the signed-out account `id`, chosen
    /// in Switch Accounts: what it signs in with is typed.
    pub fn expect_account(&mut self, state: &AppState, id: &str) {
        let typed = state
            .signed_out_accounts
            .iter()
            .find(|account| account.id == id)
            .and_then(|account| account.sign_in_name.clone());
        self.expected = typed.is_some();
        self.username = typed.unwrap_or_default();
    }

    /// The sign-in's failure goes as another form takes the card.
    fn leave_failure(&mut self, cx: &mut Cx<'_>) {
        self.missing = (false, false);
        if matches!(cx.state().discord_link, Some(DiscordLink::Failed(_))) {
            cx.dispatch(Action::CancelDiscordLink);
        }
    }

    /// Lets go of what a recovery screen held: the link, code and new
    /// password, and the review being written.
    fn forget_recovery(&mut self) {
        forget(&mut self.recover);
        forget(&mut self.new_password);
        self.review = None;
        self.signal = None;
        self.note.clear();
        self.review_sent = false;
    }

    /// Takes in what changed for the sign-in screen: the QR code to show,
    /// and whether a saved session can be tried again. Back on it with no
    /// account (signed out, the preview left), Matrix's ID takes the keys.
    pub fn sync(&mut self, state: &AppState, root: &std::path::Path) -> Task<Message> {
        let reset = std::mem::replace(&mut self.reset, state.reset_version) != state.reset_version;
        self.take_in(state, root);
        let phase = phase(state.discord_link.as_ref());
        let changed = std::mem::replace(&mut self.phase, phase) != phase;
        if state.preview || state.account.is_some() {
            return Task::none();
        }
        // The field a phase asks for takes the keys as it comes, as
        // Discord's: the two-factor code, a recovery screen's text, and
        // back on the form, the email or phone number.
        match state.discord_link.as_ref() {
            Some(DiscordLink::Mfa { .. }) if changed => operation::focus(MFA),
            Some(DiscordLink::Recover(Recover::NewPassword { .. })) if changed => {
                operation::focus(recover::NEW_PASSWORD)
            }
            Some(DiscordLink::Location { .. } | DiscordLink::Recover(_)) if changed => {
                operation::focus(recover::TEXT)
            }
            None if reset || (changed && self.register.is_none()) => {
                operation::focus(if std::mem::take(&mut self.expected) {
                    PASSWORD
                } else {
                    USERNAME
                })
            }
            _ => Task::none(),
        }
    }

    fn take_in(&mut self, state: &AppState, root: &std::path::Path) {
        if !state.busy {
            self.starting = false;
        }
        // Signed out of here later, its login was on this PC.
        if state.account.is_some() {
            self.elsewhere = Some(false);
        } else if !state.preview && !state.busy {
            self.elsewhere
                .get_or_insert_with(|| signed_in_elsewhere(root, is_portable(root)));
        }
        if state.preview || state.account.is_some() {
            self.code = None;
            self.starting = false;
            // Signed in: what the screen held goes, so signing out finds it
            // empty, its secrets let go of: the token pasted, kept until
            // now to fix a refused one, the password, the register form,
            // the two-factor code and the recovery screens'.
            if state.account.is_some() {
                forget(&mut self.token);
                self.token_open = false;
                forget(&mut self.password);
                forget(&mut self.mfa);
                self.forget_recovery();
                if let Some(mut form) = self.register.take() {
                    form.forget();
                }
                self.show_password = false;
                self.show_token = false;
                self.missing = (false, false);
                self.wipe_confirm = false;
                self.wipe_failed = None;
            }
            return;
        }
        match &state.discord_qr {
            Some(QrLink::Code(address)) => {
                if self
                    .code
                    .as_ref()
                    .is_none_or(|(shown, ..)| shown != address)
                {
                    self.code = qr_code(address).map(|(code, side)| (address.clone(), code, side));
                }
            }
            _ => self.code = None,
        }
        // Discord's answer to the review sent: taken, the form goes; refused,
        // it stays as written, to send again.
        if self.review_sent
            && let Some(DiscordLink::Suspended(suspension)) = &state.discord_link
        {
            if suspension.notice.is_some() {
                self.review_sent = false;
                self.review = None;
                self.signal = None;
                self.note.clear();
            } else if suspension.error.is_some() {
                self.review_sent = false;
            }
        }
        if MATRIX {
            self.restore_available = backcord_core::chat::can_restore(root);
        }
    }
}

fn is_portable(root: &std::path::Path) -> bool {
    backcord_core::portable_directory().is_some_and(|portable| portable == root)
}

/// Whether the `portable` data folder `root` came with an account, signed in
/// on another PC: its login stayed there.
pub(crate) fn signed_in_elsewhere(root: &std::path::Path, portable: bool) -> bool {
    portable && root.join("discord-account.json").is_file()
}

/// The sign-in screen: the wordmark, then the card, centred, on the
/// rail's ground.
pub fn view<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    // Tab goes among its fields (`app::focus`).
    container(screen(cx))
        .id(iced::widget::Id::new(crate::app::focus::START))
        .into()
}

fn screen<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let state = cx.state;
    let rail = theme.rail;
    if cx.sign_in.starting {
        // Discord's loading tip under the notice, as its loading screen's.
        return container(
            column![
                text(backcord_iced_kit::i18n::t(
                    state.notice.clone().unwrap_or_default(),
                ))
                .size(14)
                .color(theme.muted),
                text(crate::loading_tips::shown_tip(cx.sign_in.tip))
                    .size(14)
                    .color(theme.muted)
                    .align_x(Alignment::Center),
            ]
            .spacing(12)
            .max_width(420)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .style(move |_| fill(rail))
        .into();
    }
    if !MATRIX {
        return backcord_view(cx);
    }
    let form = matrix_form(cx);
    let divider = bar(theme.line, 1, Length::Fill);
    let mark = cx
        .look
        .glyph(Icon::Logo, 44, theme.accent)
        .boxed(72)
        .style({
            let raised = theme.raised;
            move |_| rounded(raised, 24)
        });
    let preview = column![
        mark,
        text(backcord_iced_kit::i18n::tr("Just looking?"))
            .size(20)
            .font(BOLD)
            .color(theme.text)
            .align_x(Alignment::Center),
        text(backcord_iced_kit::i18n::tr(
            "Try the layout with sample conversations. Nothing leaves this computer."
        ))
        .size(16)
        .color(theme.secondary)
        .align_x(Alignment::Center)
        .width(Length::Fill),
        action(
            theme,
            backcord_iced_kit::i18n::tr("Explore local preview"),
            Kind::Plain,
            (!state.busy).then_some(Message::SignIn(Event::Preview)),
        )
        .wide(36.0),
    ]
    .spacing(12)
    .width(220)
    .align_x(Alignment::Center);
    let card = container(
        // Shrink, so the line between takes the height of what's beside it.
        row![container(form).width(Length::Fill), divider, preview]
            .spacing(32)
            .height(Length::Shrink)
            .align_y(Alignment::Center),
    )
    .padding(32)
    .max_width(760)
    .style({
        let chat = theme.chat;
        move |_| container::Style {
            shadow: card_shadow(),
            ..rounded(chat, 12)
        }
    });
    // That the GPU failed to start shows here too, above the card.
    let body = column![]
        .push(crate::banners::network_banner(cx))
        .push(crate::banners::gpu_banner(cx))
        .push(crate::banners::settings_banner(cx))
        .push(crate::banners::crash_banner(cx))
        .push(crate::banners::went_back_banner(cx))
        .push(card)
        .spacing(16)
        .max_width(760);
    let page = scroll_view(
        container(body)
            .padding(Padding {
                top: 0.0,
                right: 24.0,
                bottom: 24.0,
                left: 24.0,
            })
            .width(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fixed((cx.look.window.height - 64.0).max(0.0))),
    )
    .height(Length::Fill);
    let wordmark = container(
        text(backcord_iced_kit::i18n::tr("BACKCORD"))
            .size(24)
            .font(BOLD)
            .color(theme.accent),
    )
    .padding(Padding {
        top: 24.0,
        right: 0.0,
        bottom: 0.0,
        left: 32.0,
    })
    .height(64);
    container(stack![column![wordmark, page]])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| fill(rail))
        .into()
}

/// The card's id, for the tests.
pub const CARD: &str = "sign-in-card";
/// The QR code's side of the card shows in a window at least this wide,
/// as Discord's does.
pub const QR_FROM: f32 = 830.0;
/// The card's widths: with the QR code's side, and without it.
const WIDE_CARD: f32 = 784.0;
const NARROW_CARD: f32 = 480.0;
/// Where Discord sends someone who forgot their password, and where it
/// makes an account: both in the browser.
const REGISTER_PAGE: &str = "https://discord.com/register";

/// The BACKCORD sign-in, laid out as Discord's: one card centred on the
/// theme's ground, BACKCORD's logo in the corner. The card's left side signs
/// in with an email or phone number and a password and, under "or", with
/// a token; its right side, in a window at least [QR_FROM] wide, with the QR
/// code Discord's phone app scans. The two-factor code, the captcha and the
/// check take the card over, with Back.
fn backcord_view<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    use iced::widget::Id;
    use iced::{Background, Gradient, Radians, gradient};
    let theme = cx.look.theme;
    let state = cx.state;
    let window = cx.look.window;
    let step = matches!(
        state.discord_link,
        Some(
            DiscordLink::Checking
                | DiscordLink::Captcha(_)
                | DiscordLink::Mfa { .. }
                | DiscordLink::Disabled { .. }
                | DiscordLink::Location { .. }
                | DiscordLink::Recover(_)
                | DiscordLink::Suspended(_)
        )
    );
    let registering = cx.sign_in.register.is_some();
    let wide = !step && !registering && window.width >= QR_FROM;
    let inside: Element<'a, Message> = if step {
        column![
            link_panel(cx),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Back"),
                Kind::Plain,
                Some(Message::SignIn(Event::Back)),
            )
            .wide(44.0),
        ]
        .spacing(20)
        .width(Length::Fill)
        .into()
    } else if registering {
        register::view(cx)
    } else if wide {
        // Shrink, so the line between takes the height of what's beside it.
        row![
            container(form_side(cx)).width(Length::Fill),
            bar(theme.line, 1, Length::Fill),
            qr_side(cx),
        ]
        .spacing(32)
        .height(Length::Shrink)
        .align_y(Alignment::Center)
        .into()
    } else {
        form_side(cx)
    };
    let most = if wide { WIDE_CARD } else { NARROW_CARD };
    let card = container(inside)
        .id(Id::new(CARD))
        .padding(32)
        .width(Length::Fill)
        .max_width(most)
        .style({
            let (chat, line) = (theme.chat, theme.line);
            move |_| container::Style {
                shadow: card_shadow(),
                ..crate::style::outlined(chat, line, 8)
            }
        });
    let muted = theme.muted;
    let footer = column![
        wipe(cx),
        link(
            theme,
            backcord_iced_kit::i18n::tr("Local preview"),
            (!state.busy).then_some(Message::SignIn(Event::Preview)),
        ),
        text(backcord_iced_kit::i18n::tr(
            "BACKCORD isn't affiliated with Discord in any way: they're two different clients, each able to do different things."
        ))
        .size(12)
        .color(muted)
        .align_x(Alignment::Center)
        .width(Length::Fill),
        text(match crate::build().version {
            version if version.is_empty() => "BACKCORD".to_owned(),
            version => format!("BACKCORD v{version}"),
        })
        .size(12)
        .color(muted),
        text(backcord_iced_kit::i18n::tr("© BACKDOOR™ All rights reserved."))
            .size(12)
            .color(muted)
            .align_x(Alignment::Center),
    ]
    .spacing(6)
    .align_x(Alignment::Center)
    .width(Length::Fill)
    .max_width(most);
    // The card sits in the window's middle while it fits, and scrolls from
    // the top once it doesn't: the room above it is what its likely height
    // leaves, so a taller card than guessed only scrolls further.
    let tall = likely_height(cx, step, wide);
    let above = ((window.height - tall) / 2.0).max(56.0);
    let page = scroll_view(
        container(
            column![card, footer]
                .spacing(16)
                .align_x(Alignment::Center)
                .width(Length::Fill),
        )
        .padding(Padding {
            top: above,
            right: 16.0,
            bottom: 24.0,
            left: 16.0,
        })
        .width(Length::Fill)
        .center_x(Length::Fill),
    )
    .height(Length::Fill);
    let top = container(
        row![
            match crate::rail::app_logo(&theme.id, 28) {
                Some(logo) => Pic::square(logo, 28.0).into(),
                None => Element::from(cx.look.glyph(Icon::Logo, 24, theme.accent)),
            },
            text("BACKCORD").size(16).font(BOLD).color(theme.text),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(16);
    // The theme's ground, warmed towards its accent at the far corner.
    let (from, to) = (
        theme.rail,
        crate::theme::mix(theme.rail, theme.accent, 0.78),
    );
    container(stack![
        page,
        column![
            crate::banners::network_banner(cx),
            crate::banners::gpu_banner(cx),
            crate::banners::settings_banner(cx),
            crate::banners::crash_banner(cx),
            crate::banners::went_back_banner(cx),
            top
        ]
    ])
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| {
        let linear = gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_4 * 3.0))
            .add_stop(0.0, from)
            .add_stop(1.0, to);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(linear))),
            ..Default::default()
        }
    })
    .into()
}

/// "Can't log in? Reset everything", under the card: on a press, what it
/// deletes and the buttons to do it or not. It empties BACKCORD's data
/// folder on the next start, as deleting it by hand does, and forgets the
/// login on this computer; Discord isn't told.
fn wipe<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let sign_in = cx.sign_in;
    if !sign_in.wipe_confirm {
        return action(
            theme,
            backcord_iced_kit::i18n::tr("CAN'T LOG IN? RESET EVERYTHING"),
            Kind::Danger,
            Some(Message::SignIn(Event::WipeAsk)),
        )
        .into();
    }
    let mut asked = column![
        text(backcord_iced_kit::i18n::tr(
            "BACKCORD restarts and deletes everything it keeps on this computer: settings, layout, saved logins, cookies and caches. It's as if it were installed for the first time. Your Discord account isn't touched."
        ))
        .size(14)
        .color(theme.text)
        .align_x(Alignment::Center)
        .width(Length::Fill),
        row![
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Plain,
                Some(Message::SignIn(Event::WipeCancel)),
            ),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Reset everything and restart"),
                Kind::Danger,
                Some(Message::SignIn(Event::Wipe)),
            ),
        ]
        .spacing(12),
    ]
    .spacing(12)
    .align_x(Alignment::Center)
    .width(Length::Fill);
    if let Some(failed) = &sign_in.wipe_failed {
        asked = asked.push(text(failed.as_str()).size(13).color(theme.danger_text));
    }
    asked.into()
}

/// How tall the card and what's under it likely are, for the room above
/// them: the form's parts as they stand, a step's panel, or the QR code's
/// side when that's the taller.
fn likely_height(cx: Ctx<'_>, step: bool, wide: bool) -> f32 {
    let state = cx.state;
    let footer = 110.0;
    if step {
        return 64.0 + 260.0 + footer;
    }
    if cx.sign_in.register.is_some() {
        return 64.0 + 860.0 + footer;
    }
    let mut form = 64.0 + 70.0 + 2.0 * 72.0 + 30.0 + 44.0 + 40.0 + 40.0;
    form += if cx.sign_in.token_open { 190.0 } else { 44.0 };
    form += 58.0 * (state.saved_accounts.len() + state.signed_out_accounts.len()) as f32;
    if !state.signed_out_accounts.is_empty() {
        form += 38.0;
    }
    if backcord_core::chat::PASSKEYS {
        form += 30.0;
    }
    if cx.sign_in.elsewhere == Some(true) {
        form += 80.0;
    }
    if state.notice.is_some() || matches!(state.discord_link, Some(DiscordLink::Failed(_))) {
        form += 60.0;
    }
    let qr = if wide { 64.0 + 340.0 } else { 0.0 };
    form.max(qr) + footer
}

/// The card's left side: Discord's welcome, the email or phone number and
/// the password with the way back to it, Log In and Register; under "or",
/// signing in with a token. The accounts used here before come first, to go
/// back to without signing in again.
fn form_side<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let state = cx.state;
    let form = cx.sign_in;
    let busy = state.busy;
    let open = !busy;
    let mut side = column![
        text(backcord_iced_kit::i18n::tr("Welcome back!"))
            .size(24)
            .font(crate::fonts::SEMIBOLD)
            .color(theme.text)
            .align_x(Alignment::Center)
            .width(Length::Fill),
        text(backcord_iced_kit::i18n::tr(
            "We're so excited to see you again!"
        ))
        .size(16)
        .color(theme.secondary)
        .align_x(Alignment::Center)
        .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);
    if form.elsewhere == Some(true) {
        side = side.push(
            text(backcord_iced_kit::i18n::tr(
                "This portable BACKCORD has your settings, but a login can't move to another PC: it stays protected on the one where you signed in. Sign in again here.",
            ))
            .size(14)
            .color(theme.text)
            .align_x(Alignment::Center)
            .width(Length::Fill),
        );
    }
    if !state.saved_accounts.is_empty() || !state.signed_out_accounts.is_empty() {
        side = side.push(Space::new().height(12));
        side = side.push(saved_accounts(cx, open));
    }
    // Discord turned the login and password away: said beside both fields.
    let invalid = matches!(
        &state.discord_link,
        Some(DiscordLink::Failed(note)) if note == backcord_core::application::INVALID_LOGIN
    )
    .then(|| backcord_iced_kit::i18n::tr(backcord_core::application::INVALID_LOGIN));
    // A field Log In found empty says so, as Discord's.
    let empty = backcord_iced_kit::i18n::tr(backcord_core::application::FIELD_REQUIRED);
    let (login_wrong, password_wrong) = (
        form.missing.0.then_some(empty).or(invalid),
        form.missing.1.then_some(empty).or(invalid),
    );
    let mut login = field(theme, USERNAME, "", &form.username, false, open).style(field_look_or(
        theme,
        open,
        login_wrong.is_some(),
    ));
    let mut password = field(
        theme,
        PASSWORD,
        "",
        &form.password,
        !form.show_password,
        open,
    )
    .style(field_look_or(theme, open, password_wrong.is_some()));
    if open {
        login = login
            .on_input(|text| Message::SignIn(Event::Username(text)))
            .on_submit(Message::SignIn(Event::DiscordLogin));
        password = password
            .on_input(|text| Message::SignIn(Event::Password(text)))
            .on_submit(Message::SignIn(Event::DiscordLogin));
    }
    let eye = |shown: bool, toggle: Event| {
        cx.look
            .icon_button(
                if shown { Icon::EyeOff } else { Icon::Eye },
                backcord_iced_kit::i18n::tr(if shown {
                    "Hide Password"
                } else {
                    "View Password"
                }),
                Message::SignIn(toggle),
            )
            .size(36.0, 18)
            .ink(theme.muted)
    };
    // Log In always answers, as Discord's: empty, the field says so.
    let ready = open;
    let log_in = action(
        theme,
        if busy {
            backcord_iced_kit::i18n::tr("Connecting...")
        } else {
            backcord_iced_kit::i18n::tr("Log In")
        },
        Kind::Primary,
        ready.then_some(Message::SignIn(Event::DiscordLogin)),
    )
    .wide(44.0);
    side = side
        .push(Space::new().height(12))
        .push(
            column![
                required_or(
                    theme,
                    backcord_iced_kit::i18n::tr("Email or phone number"),
                    login_wrong
                ),
                login
            ]
            .spacing(8),
        )
        .push(Space::new().height(12))
        .push(
            column![
                required_or(
                    theme,
                    backcord_iced_kit::i18n::tr("Password"),
                    password_wrong
                ),
                row![
                    container(password).width(Length::Fill),
                    eye(form.show_password, Event::TogglePassword)
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                link(
                    theme,
                    backcord_iced_kit::i18n::tr("Forgot your password?"),
                    open.then_some(Message::SignIn(Event::Forgot)),
                ),
            ]
            .spacing(8),
        )
        .push(Space::new().height(12))
        .push(log_in);
    // Windows asks for one of the account's passkeys.
    if backcord_core::chat::PASSKEYS {
        side = side.push(link(
            theme,
            backcord_iced_kit::i18n::tr("Sign in with a passkey"),
            open.then_some(Message::SignIn(Event::Passkey)),
        ));
    }
    if let Some(DiscordLink::Failed(note)) = &state.discord_link
        && invalid.is_none()
    {
        side = side
            .push(crate::form::error(theme, backcord_iced_kit::i18n::t(note)).width(Length::Fill));
    }
    if let Some(notice) = &state.notice {
        side = side.push(
            text(backcord_iced_kit::i18n::t(notice))
                .size(14)
                .color(if busy {
                    theme.secondary
                } else {
                    theme.danger_text
                })
                .align_x(Alignment::Center)
                .width(Length::Fill),
        );
    }
    side = side.push(link(
        theme,
        backcord_iced_kit::i18n::tr("I have a link from Discord's email"),
        open.then_some(Message::SignIn(Event::OpenLink)),
    ));
    side = side.push(
        row![
            text(backcord_iced_kit::i18n::tr("Need an account?"))
                .size(14)
                .color(theme.muted),
            link(
                theme,
                backcord_iced_kit::i18n::tr("Register"),
                open.then_some(Message::SignIn(Event::Register)),
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .wrap(),
    );
    // Under "or", the one way Discord's own card doesn't have: a token.
    let line = || bar(theme.line, Length::Fill, 1);
    side = side.push(Space::new().height(4)).push(
        row![
            line(),
            text(backcord_iced_kit::i18n::tr("or"))
                .size(12)
                .font(BOLD)
                .color(theme.muted)
                .wrapping(text::Wrapping::None),
            line(),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );
    if form.token_open {
        let mut token = field(
            theme,
            TOKEN,
            backcord_iced_kit::i18n::tr("Discord token"),
            &form.token,
            !form.show_token,
            open,
        )
        .style(field_look(theme, open));
        if open {
            token = token
                .on_input(|text| Message::SignIn(Event::Token(text)))
                .on_submit(Message::SignIn(Event::LinkToken));
        }
        side = side.push(
            column![
                required(theme, backcord_iced_kit::i18n::tr("Token")),
                row![container(token).width(Length::Fill), eye(form.show_token, Event::ToggleToken)]
                    .spacing(4)
                    .align_y(Alignment::Center),
                text(backcord_iced_kit::i18n::tr(
                    "Anyone with your token can use your account. Paste it only here, and never share it."
                ))
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Log in with token"),
                    Kind::Primary,
                    (open && !form.token.trim().is_empty())
                        .then_some(Message::SignIn(Event::LinkToken)),
                )
                .wide(44.0),
            ]
            .spacing(8),
        );
    } else {
        side = side.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Log in with token"),
                Kind::Plain,
                open.then_some(Message::SignIn(Event::OpenToken)),
            )
            .wide(44.0),
        );
    }
    side.into()
}

/// The card's right side: the QR code Discord's phone app scans, shown on
/// asking (the code's link to Discord starts then), who scanned it once
/// someone has, and what to do with it.
fn qr_side<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let qr = cx.state.discord_qr.as_ref();
    let scanned = match qr {
        Some(QrLink::Scanned { name, avatar }) => Some((name.as_str(), avatar.as_str())),
        _ => None,
    };
    let code = cx
        .sign_in
        .code
        .as_ref()
        .filter(|_| matches!(qr, Some(QrLink::Code(_))));
    let inside: Element<'a, Message> = match (code, scanned, qr) {
        (Some((_, code, side)), ..) => Pic::square(code.clone(), *side).into(),
        // Who scanned it, by their picture, as Discord's card shows them.
        (None, Some((name, avatar)), _) => column![
            cx.face(crate::pictures::Face::new(Some(avatar), name, 64.0)),
            text(name)
                .size(16)
                .font(BOLD)
                .color(theme.text)
                .align_x(Alignment::Center)
                .wrapping(text::Wrapping::WordOrGlyph),
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .into(),
        (None, None, Some(QrLink::Starting | QrLink::Code(_))) => {
            text(backcord_iced_kit::i18n::tr("Getting a code..."))
                .size(14)
                .color(theme.muted)
                .align_x(Alignment::Center)
                .into()
        }
        (None, None, Some(QrLink::Captcha(_))) => column![
            text(backcord_iced_kit::i18n::tr(
                "Solve the captcha in your browser"
            ))
            .size(14)
            .color(theme.secondary)
            .align_x(Alignment::Center),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Open it again"),
                Kind::Plain,
                Some(Message::SignIn(Event::OpenCaptcha)),
            )
            .small(),
            link(
                theme,
                backcord_iced_kit::i18n::tr("Start over"),
                Some(Message::SignIn(Event::NewCode)),
            ),
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .into(),
        // No code could be had: why, and Try again.
        (None, None, Some(QrLink::Failed(note))) => column![
            text(backcord_iced_kit::i18n::t(note))
                .size(13)
                .color(theme.danger_text)
                .align_x(Alignment::Center),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Try again"),
                Kind::Primary,
                (!cx.state.busy).then_some(Message::SignIn(Event::ShowCode)),
            )
            .small(),
        ]
        .spacing(8)
        .padding(8)
        .align_x(Alignment::Center)
        .into(),
        _ => text(backcord_iced_kit::i18n::tr("Getting a code..."))
            .size(14)
            .color(theme.muted)
            .align_x(Alignment::Center)
            .into(),
    };
    let ground = if code.is_some() {
        Color::WHITE
    } else {
        theme.sunken
    };
    let outline = theme.outline_field;
    let square = container(inside)
        .center(192)
        .style(move |_| crate::style::outlined(ground, outline, 8));
    let (heading, words) = match scanned {
        Some((name, _)) => (
            backcord_iced_kit::i18n::tr("Confirm on your phone").to_owned(),
            backcord_iced_kit::i18n::t(format!(
                "Linking {name}. Tap Log In on your phone to finish."
            )),
        ),
        None => (
            backcord_iced_kit::i18n::tr("Log in with QR Code").to_owned(),
            backcord_iced_kit::i18n::tr(
                "Scan this with the Discord mobile app to log in instantly.",
            )
            .to_owned(),
        ),
    };
    let mut side = column![
        square,
        text(heading)
            .size(24)
            .font(crate::fonts::SEMIBOLD)
            .color(theme.text)
            .align_x(Alignment::Center)
            .width(Length::Fill),
        text(words)
            .size(16)
            .color(theme.secondary)
            .align_x(Alignment::Center)
            .width(Length::Fill),
    ]
    .spacing(16)
    .width(240)
    .align_x(Alignment::Center);
    // Discord's "Not you? Start over": a new code for someone else.
    if scanned.is_some() {
        side = side.push(link(
            theme,
            backcord_iced_kit::i18n::tr("Not you? Start over"),
            Some(Message::SignIn(Event::NewCode)),
        ));
    }
    side.into()
}

/// The card's fields: the theme's field ground in its field outline, so
/// they show on a card as dark as they are; ringed in the accent while
/// they have the keys.
fn field_look(
    theme: &Theme,
    enabled: bool,
) -> impl Fn(&iced::Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style + use<>
{
    field_look_or(theme, enabled, false)
}

/// [`field_look`], edged in red when Discord turned the field down.
fn field_look_or(
    theme: &Theme,
    enabled: bool,
    wrong: bool,
) -> impl Fn(&iced::Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style + use<>
{
    let plain = crate::controls::field_style(theme, theme.field, enabled);
    let outline = theme.outline_field;
    let danger = theme.danger;
    move |iced, status| {
        let mut look = plain(iced, status);
        if wrong {
            look.border = crate::style::edge(danger, 6);
        } else if look.border.width == 0.0 {
            look.border = crate::style::edge(outline, 6);
        }
        look
    }
}

/// A field's name over it, with the red star of one that can't be left
/// empty.
fn required<'a>(theme: &Theme, words: &'a str) -> Element<'a, Message> {
    required_or(theme, words, None)
}

/// A required field's label, red with what's wrong after it when Discord
/// turned the field down, as Discord's sign-in shows "Login or password is
/// invalid." beside both of its fields.
fn required_or<'a>(theme: &Theme, words: &'a str, wrong: Option<&'a str>) -> Element<'a, Message> {
    let ink = if wrong.is_some() {
        theme.danger_text
    } else {
        theme.secondary
    };
    let mut label = row![
        text(words).size(14).font(crate::fonts::SEMIBOLD).color(ink),
        text("*").size(14).font(BOLD).color(theme.danger_text),
    ]
    .spacing(4);
    if let Some(wrong) = wrong {
        label = label.push(
            text(format!("- {wrong}"))
                .size(14)
                .font(crate::fonts::MEDIUM)
                .color(theme.danger_text),
        );
    }
    label.into()
}

/// Words that act as a link, in the theme's link colour: greyed without a
/// message.
fn link<'a>(theme: &Theme, words: &'a str, message: Option<Message>) -> Element<'a, Message> {
    use iced::widget::button;
    let (ink, lit, faint) = (theme.link, theme.accent_hover, theme.faint);
    let enabled = message.is_some();
    button(text(words).size(14).font(crate::fonts::MEDIUM))
        .padding(0)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            text_color: if !enabled {
                faint
            } else if crate::controls::lights(status) {
                lit
            } else {
                ink
            },
            ..Default::default()
        })
        .by_keys_as(
            words,
            crate::widgets::press::Role::Button,
            theme.text,
            enabled,
        )
}

/// The saved accounts on the sign-in screen: each one's picture and name,
/// signing in with its kept login on a click.
fn saved_accounts<'a>(cx: Ctx<'a>, open: bool) -> Element<'a, Message> {
    use iced::widget::button;
    let theme = cx.look.theme;
    let mut list = column![label(theme, backcord_iced_kit::i18n::tr("SAVED ACCOUNTS"))]
        .spacing(6)
        .width(Length::Fill);
    for saved in &cx.state.saved_accounts {
        let line = row![
            cx.face(crate::pictures::Face::new(
                saved.avatar.as_deref(),
                &saved.name,
                32.0
            )),
            container(
                crate::elide::elide(saved.name.as_str())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
            )
            .width(Length::Fill),
        ];
        // Bot Accounts: a bot wears its badge.
        let line = if backcord_core::botlogin::is_bot_account(&saved.id) {
            line.push(cx.blurple_tag("BOT", 1.0))
        } else {
            line
        };
        let line = line
            .push(cx.look.glyph(Icon::ArrowRight, 16, theme.muted))
            .spacing(10)
            .align_y(Alignment::Center);
        list = list.push(
            button(line)
                .padding([8, 10])
                .width(Length::Fill)
                .on_press_maybe(open.then(|| Message::SignIn(Event::UseSaved(saved.id.clone()))))
                .style(crate::controls::lit_style(
                    Some(theme.raised),
                    theme.active,
                    8.0,
                ))
                .by_keys_as(
                    saved.name.as_str(),
                    crate::widgets::press::Role::Button,
                    theme.text,
                    open,
                ),
        );
    }
    // Those Discord signed out: kept, as Discord's sign-in keeps them, to
    // sign in to again with the password, the email already typed.
    for account in &cx.state.signed_out_accounts {
        let who = column![
            crate::elide::elide(account.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text),
            crate::elide::elide(backcord_iced_kit::i18n::tr(
                "Signed out · type your password"
            ))
            .size(12)
            .color(theme.muted),
        ]
        .width(Length::Fill);
        let line = row![
            cx.face(crate::pictures::Face::new(
                account.avatar.as_deref(),
                &account.name,
                32.0
            )),
            who,
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let forget = cx
            .look
            .icon_button(
                Icon::X,
                backcord_iced_kit::i18n::tr("Remove"),
                open.then(|| Message::SignIn(Event::ForgetSignedOut(account.id.clone()))),
            )
            .size(26.0, 14)
            .ink(theme.muted);
        list = list.push(
            row![
                button(line)
                    .padding([8, 10])
                    .width(Length::Fill)
                    .on_press_maybe(
                        open.then(|| Message::SignIn(Event::SignInAgain(account.id.clone())))
                    )
                    .style(crate::controls::lit_style(
                        Some(theme.raised),
                        theme.active,
                        8.0,
                    ))
                    .by_keys_as(
                        account.name.as_str(),
                        crate::widgets::press::Role::Button,
                        theme.text,
                        open,
                    ),
                forget,
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if !cx.state.signed_out_accounts.is_empty() {
        list = list.push(
            text(backcord_iced_kit::i18n::tr(
                "Signing in again brings back what this computer keeps of the account: drafts, bookmarks, scheduled messages.",
            ))
            .size(12)
            .color(theme.muted)
            .width(Length::Fill),
        );
    }
    list.into()
}

/// Discord's linking, phase by phase: the warning and its buttons (the
/// token's field under them once asked for), the code and what to do with
/// it, the captcha, the token being checked.
pub(crate) fn link_panel<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let form = ctx.sign_in;
    let link = ctx.state.discord_link.as_ref();
    // The QR code's linking shows while the form's has nothing to say.
    if matches!(link, None | Some(DiscordLink::Failed(_)))
        && let Some(qr) = ctx.state.discord_qr.as_ref().filter(|qr| qr.running())
    {
        return qr_panel(ctx, qr);
    }
    let qr_failed = match &ctx.state.discord_qr {
        Some(QrLink::Failed(note)) => Some(note),
        _ => None,
    };
    match link {
        None | Some(DiscordLink::Failed(_)) => {
            let warning = container(
                row![
                    ctx.look.glyph(Icon::TriangleAlert, 18, theme.danger),
                    text(backcord_iced_kit::i18n::tr(
                        "Discord doesn't allow apps like BACKCORD on personal accounts. \
                         Linking puts your account at some risk of being suspended."
                    ))
                    .size(14)
                    .color(theme.text)
                    .width(Length::Fill),
                ]
                .spacing(10),
            )
            .padding(12)
            .width(Length::Fill)
            .style({
                let danger = theme.danger;
                move |_| {
                    crate::style::outlined(
                        Color { a: 0.1, ..danger },
                        Color { a: 0.35, ..danger },
                        8.0,
                    )
                }
            });
            let mut panel = column![warning].spacing(12).width(Length::Fill);
            if let Some(note) = match link {
                Some(DiscordLink::Failed(note)) => Some(note),
                _ => qr_failed,
            } {
                panel = panel.push(
                    crate::form::error(theme, backcord_iced_kit::i18n::t(note)).width(Length::Fill),
                );
            }
            let again = (link.is_some() || qr_failed.is_some()) && !form.token_open;
            let mut buttons = row![action(
                theme,
                if again {
                    backcord_iced_kit::i18n::tr("Try again")
                } else {
                    backcord_iced_kit::i18n::tr("Show the code")
                },
                if form.token_open {
                    Kind::Plain
                } else {
                    Kind::Primary
                },
                Some(Message::SignIn(Event::ShowCode)),
            )]
            .spacing(8);
            if !form.token_open {
                buttons = buttons.push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Use a token"),
                    Kind::Plain,
                    Some(Message::SignIn(Event::OpenToken)),
                ));
            }
            panel = panel.push(buttons);
            if form.token_open {
                panel = panel.push(
                    column![
                        label(theme, backcord_iced_kit::i18n::tr("TOKEN")),
                        row![
                            field(
                                theme,
                                TOKEN,
                                backcord_iced_kit::i18n::tr("Discord token"),
                                &form.token,
                                true,
                                true
                            )
                            .on_input(|text| Message::SignIn(Event::Token(text)))
                            .on_submit(Message::SignIn(Event::LinkToken)),
                            action(
                                theme,
                                backcord_iced_kit::i18n::tr("Link"),
                                Kind::Primary,
                                (!form.token.is_empty())
                                    .then_some(Message::SignIn(Event::LinkToken)),
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        text(backcord_iced_kit::i18n::tr(
                            "Anyone with your token can use your account. Paste it only \
                             here, and never share it."
                        ))
                        .size(14)
                        .color(theme.secondary)
                        .width(Length::Fill),
                    ]
                    .spacing(8),
                );
            }
            panel.into()
        }
        Some(DiscordLink::Mfa {
            error,
            passkey,
            sms,
            texted,
            totp,
            ..
        }) => {
            // Once texted, the code is the one on the phone, as Discord says;
            // an account without an authenticator app takes a backup code.
            let asked = match texted {
                Some(phone) if !phone.is_empty() => backcord_iced_kit::i18n::t(format!(
                    "We sent a message to {phone}. Enter the code from it."
                )),
                Some(_) => backcord_iced_kit::i18n::tr(
                    "We sent a message to your phone. Enter the code from it.",
                )
                .to_owned(),
                None if !*totp => {
                    backcord_iced_kit::i18n::tr("Enter one of your 8-character backup codes.")
                        .to_owned()
                }
                None => backcord_iced_kit::i18n::tr(
                    "Enter the 6-digit code from your authenticator app \
                     (or a backup code).",
                )
                .to_owned(),
            };
            let mut panel = column![
                text(backcord_iced_kit::i18n::tr("Verification Code"))
                    .size(18)
                    .font(BOLD)
                    .color(theme.text),
                text(asked)
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill),
                field(theme, MFA, "123456", &form.mfa, false, true)
                    .on_input(|text| Message::SignIn(Event::Mfa(text)))
                    .on_submit(Message::SignIn(Event::LinkMfa)),
            ]
            .spacing(8)
            .width(Length::Fill);
            if let Some(error) = error {
                panel = panel.push(
                    crate::form::error(theme, backcord_iced_kit::i18n::t(error))
                        .width(Length::Fill),
                );
            }
            panel = panel.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Confirm"),
                    Kind::Primary,
                    Some(Message::SignIn(Event::LinkMfa)),
                )
                .wide(40.0),
            );
            // Discord's "Verify with something else": back from a texted
            // code to the app's or a backup code.
            if texted.is_some() {
                panel = panel.push(self::link(
                    theme,
                    if *totp {
                        backcord_iced_kit::i18n::tr("Use your authenticator app or a backup code")
                    } else {
                        backcord_iced_kit::i18n::tr("Use a backup code")
                    },
                    Some(Message::SignIn(Event::MfaApp)),
                ));
            }
            // Discord's "Receive auth code via SMS", for an account with
            // its phone as a second factor; again once texted.
            if *sms {
                panel = panel.push(self::link(
                    theme,
                    if texted.is_some() {
                        backcord_iced_kit::i18n::tr("Send the code again")
                    } else {
                        backcord_iced_kit::i18n::tr("Receive auth code via SMS")
                    },
                    Some(Message::SignIn(Event::MfaSms)),
                ));
            }
            // The account's passkey, which Windows asks for.
            if passkey.is_some() && backcord_core::chat::PASSKEYS {
                panel = panel.push(
                    action(
                        theme,
                        backcord_iced_kit::i18n::tr("Use a passkey or security key"),
                        Kind::Plain,
                        Some(Message::SignIn(Event::Passkey)),
                    )
                    .wide(40.0),
                );
            }
            panel.into()
        }
        // Discord's "Restore Account": the same login, with `undelete`.
        Some(DiscordLink::Disabled { scheduled, .. }) => column![
            text(if *scheduled {
                backcord_iced_kit::i18n::tr("Account Scheduled for Deletion")
            } else {
                backcord_iced_kit::i18n::tr("Account Disabled")
            })
            .size(18)
            .font(BOLD)
            .color(theme.text),
            text(if *scheduled {
                backcord_iced_kit::i18n::tr(
                    "You asked for this account to be deleted. Restore it to \
                     keep it: signing in now cancels the deletion.",
                )
            } else {
                backcord_iced_kit::i18n::tr(
                    "You disabled this account. Restore it to use it again.",
                )
            })
            .size(14)
            .color(theme.secondary)
            .width(Length::Fill),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Restore Account"),
                Kind::Primary,
                Some(Message::SignIn(Event::RestoreAccount)),
            )
            .wide(40.0),
        ]
        .spacing(8)
        .width(Length::Fill)
        .into(),
        Some(
            DiscordLink::Location { .. } | DiscordLink::Recover(_) | DiscordLink::Suspended(_),
        ) => recover::panel(ctx).unwrap_or_else(|| Space::new().into()),
        Some(DiscordLink::Checking) => text(backcord_iced_kit::i18n::tr("Logging in..."))
            .size(16)
            .color(theme.secondary)
            .into(),
        Some(DiscordLink::Captcha(_)) => column![
            text(backcord_iced_kit::i18n::tr(
                "Solve the captcha in your browser"
            ))
            .size(18)
            .font(BOLD)
            .color(theme.text),
            text(backcord_iced_kit::i18n::tr(
                "Discord wants to check you're a person before linking your \
                 account. BACKCORD opened the check in your browser: logging in finishes \
                 as soon as you solve it."
            ))
            .size(14)
            .color(theme.secondary)
            .width(Length::Fill),
            container(
                row![
                    action(
                        theme,
                        backcord_iced_kit::i18n::tr("Open it again"),
                        Kind::Plain,
                        Some(Message::SignIn(Event::OpenCaptcha)),
                    ),
                    action(
                        theme,
                        backcord_iced_kit::i18n::tr("Copy its address"),
                        Kind::Plain,
                        Some(Message::SignIn(Event::CopyCaptcha)),
                    ),
                ]
                .spacing(8)
                .wrap()
            )
            .padding(Padding {
                top: 8.0,
                ..Padding::ZERO
            }),
            text(backcord_iced_kit::i18n::tr(
                "Nothing opened? Copy its address and paste it into your browser."
            ))
            .size(14)
            .color(theme.muted)
            .width(Length::Fill),
        ]
        .spacing(8)
        .into(),
    }
}

/// The QR code's linking in [`link_panel`]: the code, who scanned it, or
/// the captcha Discord asked for once they confirmed.
fn qr_panel<'a>(ctx: crate::ctx::Ctx<'a>, qr: &'a QrLink) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let form = ctx.sign_in;
    if let QrLink::Captcha(_) = qr {
        return column![
            text(backcord_iced_kit::i18n::tr(
                "Solve the captcha in your browser"
            ))
            .size(18)
            .font(BOLD)
            .color(theme.text),
            row![
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Open it again"),
                    Kind::Plain,
                    Some(Message::SignIn(Event::OpenCaptcha)),
                ),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Copy its address"),
                    Kind::Plain,
                    Some(Message::SignIn(Event::CopyCaptcha)),
                ),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Start over"),
                    Kind::Plain,
                    Some(Message::SignIn(Event::NewCode)),
                ),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(8)
        .into();
    }
    let scanned = match qr {
        QrLink::Scanned { name, .. } => Some(name.as_str()),
        _ => None,
    };
    let code = form.code.as_ref().filter(|_| matches!(qr, QrLink::Code(_)));
    let inside: Element<'_, Message> = match (code, scanned) {
        (Some((_, code, side)), _) => Pic::square(code.clone(), *side).into(),
        (None, Some(_)) => column![
            ctx.look.glyph(Icon::Check, 40, crate::style::good(theme)),
            text(backcord_iced_kit::i18n::tr("Scanned"))
                .size(16)
                .font(BOLD)
                .color(theme.text),
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .into(),
        (None, None) => text(backcord_iced_kit::i18n::tr("Getting a code..."))
            .size(14)
            .color(theme.muted)
            .into(),
    };
    let ground = if code.is_some() {
        Color::WHITE
    } else {
        theme.sunken
    };
    let square = container(inside)
        .center(184)
        .style(move |_| rounded(ground, 12));
    let (heading, words) = match scanned {
        Some(name) => (
            backcord_iced_kit::i18n::tr("Confirm on your phone").to_owned(),
            backcord_iced_kit::i18n::t(format!(
                "Linking {name}. Tap Log In on your phone to finish."
            )),
        ),
        None => (
            backcord_iced_kit::i18n::tr("Scan it with the Discord app").to_owned(),
            backcord_iced_kit::i18n::tr(
                "On your phone, open Discord, go to Settings, tap Scan QR Code \
                 and point it at this code. A new one comes after a couple of \
                 minutes.",
            )
            .to_owned(),
        ),
    };
    let mut words = column![
        text(heading).size(18).font(BOLD).color(theme.text),
        text(words)
            .size(14)
            .color(theme.secondary)
            .width(Length::Fill),
    ]
    .spacing(8)
    .width(Length::Fill);
    if scanned.is_some() {
        words = words.push(link(
            theme,
            backcord_iced_kit::i18n::tr("Not you? Start over"),
            Some(Message::SignIn(Event::NewCode)),
        ));
    }
    row![square, words]
        .spacing(20)
        .align_y(Alignment::Center)
        .into()
}

/// Matrix's sign-in, in a build with Matrix.
fn matrix_form<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let state = cx.state;
    let form = &cx.sign_in;
    let open = !state.busy;
    let input = |id, placeholder, value, secure| field(theme, id, placeholder, value, secure, open);
    let mut homeserver = input(HOMESERVER, "", &form.homeserver, false);
    let mut username = input(USERNAME, "@you:matrix.org", &form.username, false);
    let mut password = input(PASSWORD, "", &form.password, true);
    if open {
        homeserver = homeserver.on_input(|text| Message::SignIn(Event::Homeserver(text)));
        username = username.on_input(|text| Message::SignIn(Event::Username(text)));
        password = password
            .on_input(|text| Message::SignIn(Event::Password(text)))
            .on_submit(Message::SignIn(Event::Login));
    }
    let mut form = column![
        title(theme, backcord_iced_kit::i18n::tr("Sign in to BACKCORD")),
        text(backcord_iced_kit::i18n::tr(
            "Use your existing Matrix account."
        ))
        .color(theme.secondary)
        .align_x(Alignment::Center)
        .width(Length::Fill),
        Space::new().height(12),
        label(theme, backcord_iced_kit::i18n::tr("HOMESERVER")),
        homeserver,
        Space::new().height(4),
        label(theme, backcord_iced_kit::i18n::tr("MATRIX ID")),
        username,
        Space::new().height(4),
        label(theme, backcord_iced_kit::i18n::tr("PASSWORD")),
        password,
        Space::new().height(12),
        action(
            theme,
            if state.busy {
                backcord_iced_kit::i18n::tr("Connecting...")
            } else {
                backcord_iced_kit::i18n::tr("Sign in")
            },
            Kind::Primary,
            open.then_some(Message::SignIn(Event::Login)),
        )
        .wide(44.0),
    ]
    .spacing(8)
    .width(Length::Fill);
    if let Some(notice) = &state.notice {
        form = form.push(
            text(backcord_iced_kit::i18n::t(notice))
                .size(16)
                .color(theme.danger_text)
                .width(Length::Fill),
        );
    }
    if cx.sign_in.restore_available && open {
        form = form.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Retry saved session"),
                Kind::Plain,
                Some(Message::SignIn(Event::Restore)),
            )
            .wide(36.0),
        );
    }
    form.push(
        text(backcord_iced_kit::i18n::tr(
            "Sign in with your Matrix password. Single sign-on isn't available yet.",
        ))
        .size(14)
        .color(theme.muted)
        .width(Length::Fill),
    )
    .into()
}

/// Above the conversation until this Matrix device is verified: a
/// recovery key verifies it, or verifying it in another client and
/// checking again.
pub fn verify_banner<'a>(cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = cx.state;
    if state.preview || state.trusted || !MATRIX {
        return None;
    }
    let theme = cx.look.theme;
    let open = !state.busy;
    let mut key = field(
        theme,
        RECOVERY,
        backcord_iced_kit::i18n::tr("Recovery key"),
        &cx.sign_in.recovery,
        true,
        open,
    );
    if open {
        key = key
            .on_input(|text| Message::SignIn(Event::Recovery(text)))
            .on_submit(Message::SignIn(Event::Recover));
    }
    let lock = cx
        .look
        .glyph(Icon::Lock, 18, theme.accent)
        .boxed(36)
        .style({
            let soft = theme.accent_soft;
            move |_| rounded(soft, 18)
        });
    let raised = theme.raised;
    Some(
        container(
            row![
                lock,
                column![
                    text(backcord_iced_kit::i18n::tr(
                        "Verify this device to send messages"
                    ))
                    .font(BOLD)
                    .color(theme.text),
                    text(backcord_iced_kit::i18n::tr(
                        "Use your Matrix recovery key, or verify BACKCORD in another client \
                         and check again."
                    ))
                    .size(14)
                    .color(theme.secondary),
                    row![
                        key,
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Recover"),
                            Kind::Primary,
                            open.then_some(Message::SignIn(Event::Recover)),
                        ),
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Check again"),
                            Kind::Plain,
                            open.then_some(Message::SignIn(Event::RefreshTrust)),
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                ]
                .spacing(8),
            ]
            .spacing(14),
        )
        .padding(16)
        .width(Length::Fill)
        .style(move |_| fill(raised))
        .into(),
    )
}

/// The card's heading.
fn title<'a>(theme: &Theme, words: &'a str) -> Element<'a, Message> {
    text(words)
        .size(24)
        .font(BOLD)
        .color(theme.text)
        .align_x(Alignment::Center)
        .width(Length::Fill)
        .into()
}

/// A field's label over it.
fn label<'a>(theme: &Theme, words: &'a str) -> Element<'a, Message> {
    text(words)
        .size(12)
        .font(BOLD)
        .color(theme.secondary)
        .into()
}

/// The QR code Discord's phone app scans to link, black on white with the
/// blank margin scanners need, at whole pixels a module, up to 176 px.
/// Grey pixels read the same in either renderer's format.
pub fn qr_code(address: &str) -> Option<(iced::advanced::image::Handle, f32)> {
    /// The blank margin scanners need, in modules.
    const QUIET: usize = 4;
    let code = qrcode::QrCode::new(address.as_bytes()).ok()?;
    let width = code.width();
    let modules = code.to_colors();
    let side = width + 2 * QUIET;
    let scale = (176 / side).max(1);
    let pixels_side = side * scale;
    let mut pixels = vec![255u8; pixels_side * pixels_side * 4];
    for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (index % pixels_side / scale, index / pixels_side / scale);
        let dark = (QUIET..QUIET + width).contains(&x)
            && (QUIET..QUIET + width).contains(&y)
            && modules[(y - QUIET) * width + (x - QUIET)] == qrcode::Color::Dark;
        if dark {
            pixel[..3].fill(0);
        }
    }
    let handle =
        iced::advanced::image::Handle::from_rgba(pixels_side as u32, pixels_side as u32, pixels);
    Some((handle, pixels_side as f32))
}
