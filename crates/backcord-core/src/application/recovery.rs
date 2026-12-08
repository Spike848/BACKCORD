//! Signing in to Discord when it asks for more than a password: a login from
//! a new location, confirmed by the link emailed or the code texted; a
//! forgotten password, and the one-time login link it can send instead; an
//! account whose email was changed, taken back with its recovery link; a
//! report's review link; and a suspended account's appeal. A password
//! reset for an account with two-factor authentication asks for its code
//! ([`ResetMfa`]) before it finishes. They are
//! phases of [`DiscordLink`], which the sign-in screen shows, and each phase
//! the person answers is one [`Action::DiscordStep`]. The pasted links,
//! codes and passwords live here only while their phase is open and never
//! show in logs. See "Sign-in and account recovery" in docs/discord/README.md.

use super::*;
use crate::chat::{MfaMethod, Standing};

/// Text that must never show in logs: its `Debug` is blank.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

/// What a link or code asked for on the recovery screen is expected to be:
/// only the words around it change, as an email's link says what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkIntent {
    /// Any link from one of Discord's emails.
    Any,
    /// The link that sets a new password.
    Reset,
    /// The link that logs in without a password.
    OneTimeLogin,
}

/// Which new password a phase sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordKind {
    /// A forgotten password.
    Reset,
    /// An account whose email was changed, taken back.
    Revert,
}

/// How an email's link ended, when it doesn't sign in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// The login location is confirmed: sign in again.
    Authorized,
    /// The report review was asked for.
    Reviewed,
    /// The account has this email again.
    Reverted(String),
}

/// The recovery screens, each with what went wrong the last time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recover {
    /// Asks for the email or phone number of the account that forgot.
    Forgot {
        error: Option<String>,
    },
    /// Asks for the link Discord emailed, or for the code it texted to
    /// `phone`; `sent` says a new code went out.
    Link {
        intent: LinkIntent,
        phone: Option<String>,
        error: Option<String>,
        sent: bool,
    },
    /// Asks for the new password the token's link allows.
    NewPassword {
        kind: PasswordKind,
        token: Secret,
        error: Option<String>,
    },
    /// The password reset waits for the account's two-factor code.
    Mfa(ResetMfa),
    Done(Done),
}

/// A password reset Discord holds back for the account's two-factor
/// authentication, as `POST /auth/reset` answers it: the reset goes again
/// with the ticket, the method and its code. The token and new password
/// wait here for that, in memory only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResetMfa {
    pub token: Secret,
    pub password: Secret,
    pub ticket: Secret,
    /// The methods Discord offers, in its order.
    pub methods: Vec<MfaMethod>,
    /// The method being used; none while choosing another, as Discord's
    /// "Verify with something else" lists them.
    pub method: Option<MfaMethod>,
    /// Where Discord texted a code, once it did.
    pub phone: Option<String>,
    pub error: Option<String>,
    /// The options of a passkey's request, when Discord offers one.
    pub passkey: Option<String>,
}

impl ResetMfa {
    /// The reset's confirmation, on the first method BACKCORD can use, or
    /// on the list when there's none (only a passkey, without Windows).
    pub fn new(
        token: Secret,
        password: Secret,
        ticket: Secret,
        methods: Vec<MfaMethod>,
        passkey: Option<String>,
    ) -> Self {
        let mut mfa = Self {
            token,
            password,
            ticket,
            methods,
            method: None,
            phone: None,
            error: None,
            passkey,
        };
        let first = mfa.usable().next();
        mfa.method = first;
        mfa
    }

    /// The methods BACKCORD can confirm with: all but a passkey where
    /// there's no Windows to ask for one, or no request of Discord's.
    pub fn usable(&self) -> impl Iterator<Item = MfaMethod> + '_ {
        let passkey = crate::chat::PASSKEYS && self.passkey.is_some();
        self.methods
            .iter()
            .copied()
            .filter(move |method| *method != MfaMethod::Passkey || passkey)
    }

    /// The code as Discord takes it for the method in use: six digits
    /// without spaces, a backup code without its dashes; nothing for a
    /// passkey, which Windows asks for once sent. None for no method.
    pub fn answer(&self, code: &str) -> Option<String> {
        let code: String = code
            .chars()
            .filter(|c| {
                !c.is_whitespace() && !(self.method == Some(MfaMethod::Backup) && *c == '-')
            })
            .collect();
        match self.method? {
            MfaMethod::App | MfaMethod::Sms | MfaMethod::Backup if !code.is_empty() => Some(code),
            MfaMethod::Passkey if self.passkey.is_some() => Some(String::new()),
            _ => None,
        }
    }
}

/// A suspended account, as Discord's sign-in refuses it: its standing and
/// violations to appeal, read with the token the refusal carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suspension {
    pub token: Secret,
    /// None while Discord's answer is awaited, or when it gave none.
    pub standing: Option<Standing>,
    /// A review was asked for, or what went wrong asking.
    pub notice: Option<String>,
    pub error: Option<String>,
}

/// What the person sent on a sign-in phase, for the task that talks to
/// Discord ([`crate::discord_link`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkStep {
    /// The link or code that confirms the login location; the sign-in goes
    /// again after it.
    Location {
        login: String,
        password: Secret,
        phone: Option<String>,
        text: Secret,
    },
    /// Text the code to `phone` again.
    ResendCode {
        phone: String,
    },
    Forgot {
        login: String,
    },
    Link {
        intent: LinkIntent,
        phone: Option<String>,
        text: Secret,
    },
    NewPassword {
        kind: PasswordKind,
        token: Secret,
        password: Secret,
    },
    /// The password reset again, with the two-factor code.
    ResetMfa {
        mfa: ResetMfa,
        code: Secret,
    },
    /// Text the code for the reset's ticket, again or the first time.
    ResetSms {
        ticket: Secret,
    },
    Review {
        token: Secret,
        violation: String,
        signal: u8,
        note: String,
    },
}

impl Application {
    /// Opens the forgotten-password screen, or the one that takes any link
    /// from a Discord email.
    pub(super) fn open_recover(&mut self, forgot: bool) -> Vec<Effect> {
        if self.state.preview || self.state.discord_linked || !cfg!(feature = "discord") {
            return vec![];
        }
        self.state.discord_link = Some(DiscordLink::Recover(if forgot {
            Recover::Forgot { error: None }
        } else {
            Recover::Link {
                intent: LinkIntent::Any,
                phone: None,
                error: None,
                sent: false,
            }
        }));
        vec![]
    }

    /// Sends what the open phase asks for: `text` is the email or phone
    /// number, the link or the code, and `password` the new password.
    pub(super) fn discord_step(&mut self, text: String, password: String) -> Vec<Effect> {
        let step = match &self.state.discord_link {
            Some(DiscordLink::Location {
                login,
                password,
                phone,
                ..
            }) if !text.trim().is_empty() => LinkStep::Location {
                login: login.clone(),
                password: password.clone(),
                phone: phone.clone(),
                text: Secret::new(text.trim()),
            },
            Some(DiscordLink::Recover(Recover::Forgot { .. })) if !text.trim().is_empty() => {
                LinkStep::Forgot {
                    login: text.trim().to_owned(),
                }
            }
            Some(DiscordLink::Recover(Recover::Link { intent, phone, .. }))
                if !text.trim().is_empty() =>
            {
                LinkStep::Link {
                    intent: *intent,
                    phone: phone.clone(),
                    text: Secret::new(text.trim()),
                }
            }
            Some(DiscordLink::Recover(Recover::NewPassword { kind, token, .. })) => {
                if !super::security::PASSWORD_LENGTH.contains(&password.chars().count()) {
                    if let Some(DiscordLink::Recover(Recover::NewPassword { error, .. })) =
                        &mut self.state.discord_link
                    {
                        *error = Some("Must be between 8 and 72 in length.".to_owned());
                    }
                    return vec![];
                }
                LinkStep::NewPassword {
                    kind: *kind,
                    token: token.clone(),
                    password: Secret::new(password),
                }
            }
            Some(DiscordLink::Recover(Recover::Mfa(mfa))) => match mfa.answer(&text) {
                Some(code) => LinkStep::ResetMfa {
                    mfa: mfa.clone(),
                    code: Secret::new(code),
                },
                None => return vec![],
            },
            _ => return vec![],
        };
        self.state.discord_link = Some(DiscordLink::Checking);
        vec![Effect::LinkDiscordStep(step)]
    }

    /// Texts the code again, on a phase that waits for one.
    pub(super) fn discord_resend(&mut self) -> Vec<Effect> {
        if let Some(DiscordLink::Recover(Recover::Mfa(mfa))) = &mut self.state.discord_link {
            if mfa.method != Some(MfaMethod::Sms) {
                return vec![];
            }
            mfa.error = None;
            mfa.phone = None;
            return vec![Effect::LinkDiscordStep(LinkStep::ResetSms {
                ticket: mfa.ticket.clone(),
            })];
        }
        let phone = match &mut self.state.discord_link {
            Some(DiscordLink::Location {
                phone: Some(phone),
                error,
                sent,
                ..
            })
            | Some(DiscordLink::Recover(Recover::Link {
                phone: Some(phone),
                error,
                sent,
                ..
            })) => {
                *error = None;
                *sent = false;
                phone.clone()
            }
            _ => return vec![],
        };
        vec![Effect::LinkDiscordStep(LinkStep::ResendCode { phone })]
    }

    /// Uses another of the reset's two-factor methods, or with none lists
    /// them; a texted code is asked for as it's chosen, unless one went.
    pub(super) fn reset_method(&mut self, method: Option<MfaMethod>) -> Vec<Effect> {
        let Some(DiscordLink::Recover(Recover::Mfa(mfa))) = &mut self.state.discord_link else {
            return vec![];
        };
        if method.is_some_and(|method| !mfa.methods.contains(&method)) {
            return vec![];
        }
        mfa.method = method;
        mfa.error = None;
        if method == Some(MfaMethod::Sms) && mfa.phone.is_none() {
            return vec![Effect::LinkDiscordStep(LinkStep::ResetSms {
                ticket: mfa.ticket.clone(),
            })];
        }
        vec![]
    }

    /// Where the reset's code was texted, or what went wrong asking.
    pub(super) fn reset_texted(&mut self, texted: Result<String, String>) {
        if let Some(DiscordLink::Recover(Recover::Mfa(mfa))) = &mut self.state.discord_link
            && mfa.method == Some(MfaMethod::Sms)
        {
            match texted {
                Ok(phone) => mfa.phone = Some(phone),
                Err(error) => mfa.error = Some(error),
            }
        }
    }

    /// Opens a link from one of Discord's emails handed to BACKCORD (a
    /// `discord://` link, or `https://discord.com/reset#token=...`) on the
    /// recovery screens, as if pasted there: a reset link asks for the new
    /// password. Nothing while an account is linked.
    pub(super) fn open_email_link(&mut self, link: String) -> Vec<Effect> {
        if self.state.preview || self.state.discord_linked || !cfg!(feature = "discord") {
            return vec![];
        }
        self.state.discord_link = Some(DiscordLink::Checking);
        vec![Effect::LinkDiscordStep(LinkStep::Link {
            intent: LinkIntent::Any,
            phone: None,
            text: Secret::new(link),
        })]
    }

    /// Asks Discord to review a violation of the suspended account.
    pub(super) fn suspended_review(
        &mut self,
        violation: String,
        signal: u8,
        note: String,
    ) -> Vec<Effect> {
        let Some(DiscordLink::Suspended(suspension)) = &mut self.state.discord_link else {
            return vec![];
        };
        if signal > 3 || note.chars().count() > super::security::REVIEW_NOTE_LENGTH {
            return vec![];
        }
        suspension.notice = None;
        suspension.error = None;
        vec![Effect::LinkDiscordStep(LinkStep::Review {
            token: suspension.token.clone(),
            violation,
            signal,
            note: note.trim().to_owned(),
        })]
    }

    /// How a code sent again went.
    pub(super) fn code_resent(&mut self, failed: Option<String>) {
        if let Some(
            DiscordLink::Location { error, sent, .. }
            | DiscordLink::Recover(Recover::Link { error, sent, .. }),
        ) = &mut self.state.discord_link
        {
            *sent = failed.is_none();
            *error = failed;
        }
    }
}
