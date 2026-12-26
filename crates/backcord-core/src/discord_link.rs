//! Linking a Discord account by QR code, or by a token the person pastes,
//! beside the chat backend, so a build without Matrix can link before
//! anything else runs. The login goes into the OS credential store; see
//! `backcord_discord::remote_auth`.

use anyhow::Context as _;
use backcord_discord::{
    api::{
        AccountDisabled, Api, DiscordError, Forgot, LoginVerification, PasswordLogin, Refused,
        Reset, ResetMfa as Answer, Suspended,
    },
    captcha, mfa,
    network::{self, Reach},
    recovery::{self, Kind},
    remote_auth::{self, Step, Stopped},
    token, webauthn,
};
use tokio::sync::mpsc::{self, UnboundedReceiver};

use crate::{
    application::{
        Done, LinkIntent, LinkStep, PasswordKind, Recover, ResetMfa, Secret, Suspension,
    },
    chat::{MfaMethod, Standing},
    runtime::{BackgroundRuntime, BackgroundTask},
};

/// How linking goes, for [`crate::application::Application::linking`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The code to show, as the address it carries.
    Code(String),
    /// Someone scanned it, by their username and avatar, and confirms on
    /// their phone.
    Scanned {
        name: String,
        avatar: String,
    },
    /// The person said no on their phone, after scanning: Discord's
    /// client shows a new code.
    Cancelled,
    /// Discord wants a captcha solved, on the page at this address.
    Captcha(String),
    /// Discord wants a two-factor code first: the ticket to send it with,
    /// the options of a passkey's request when the account has one, and
    /// what was wrong with the last try, when there was one.
    Mfa {
        ticket: String,
        passkey: Option<String>,
        error: Option<String>,
        /// The account can get the code by text message; where it went once
        /// texted.
        sms: bool,
        texted: Option<String>,
        /// The account has an authenticator app's codes.
        totp: bool,
        /// The sign-in, as Discord named it, sent back with the code.
        instance: Option<String>,
    },
    /// The account is disabled, or scheduled for deletion; see
    /// [`crate::application::DiscordLink::Disabled`].
    Disabled {
        login: String,
        password: Secret,
        scheduled: bool,
    },
    /// Discord wants the login location confirmed first; see
    /// [`crate::application::DiscordLink::Location`].
    Location {
        login: String,
        password: Secret,
        phone: Option<String>,
        error: Option<String>,
        sent: bool,
    },
    /// A forgotten password or account recovery screen.
    Recover(Recover),
    /// The account is suspended.
    Suspended(Suspension),
    /// A code texted again: what went wrong, if anything did.
    Resent(Option<String>),
    /// A password reset's two-factor code was texted: where to, partly
    /// hidden, or what went wrong.
    ResetTexted(Result<String, String>),
    /// The account is linked and its login saved.
    Linked,
    /// Discord wants the account's password changed: said before
    /// [`Progress::Linked`].
    PasswordOutdated,
    /// The code expired before anyone confirmed it.
    Expired,
    Failed(String),
    /// Discord refused a register form: its mistakes, field by field.
    Refused(Vec<(String, String)>),
    /// Whether a username can be had, by the name asked about: none when
    /// Discord didn't say.
    Username {
        name: String,
        free: Option<bool>,
    },
}

/// Starts linking an account on `runtime`: by QR code, or with `token`
/// when the person pasted one. Its progress arrives on the receiver until it
/// ends, and dropping the task stops it.
pub fn start(
    runtime: &BackgroundRuntime,
    token: Option<String>,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    let task = match token {
        Some(token) => runtime.spawn(with_token(token, report)),
        None => runtime.spawn(run(report)),
    };
    (task, progress)
}

/// Starts signing in again with the login kept for the saved account `id`,
/// as the sign-in screen's saved accounts do: Discord checks it first. The
/// progress arrives as it does for [`start`].
pub fn start_saved(
    runtime: &BackgroundRuntime,
    id: String,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    let task = runtime.spawn(async move {
        match token::saved_login(&id) {
            Ok(login) => {
                let used = login.clone();
                let report = move |step: Progress| {
                    // It's offered as signed out from now on.
                    if matches!(&step, Progress::Failed(said) if said == SAVED_LOGGED_OUT)
                        && let Err(error) = token::saved_ended(&id, &used)
                    {
                        tracing::warn!(%error, "a saved account's ended login stays listed");
                    }
                    report(step);
                };
                checked_login(login, SAVED_LOGGED_OUT, false, report).await;
            }
            Err(error) => report(Progress::Failed(words(&error))),
        }
    });
    (task, progress)
}

/// The accounts kept to switch to, the last used first, as the sign-in
/// screen offers them.
pub fn saved_accounts() -> Vec<crate::chat::SavedAccount> {
    token::saved().into_iter().map(Into::into).collect()
}

/// The accounts Discord signed out of this device, the last first, as the
/// sign-in screen offers them to sign in to again.
pub fn signed_out_accounts() -> Vec<crate::chat::SignedOutAccount> {
    token::signed_out()
        .into_iter()
        .map(|account| crate::chat::SignedOutAccount {
            id: account.id,
            name: account.name,
            avatar: account.avatar,
            sign_in_name: account.sign_in_name,
            before: account.before,
        })
        .collect()
}

/// Starts signing in with an email or phone number and a password. The
/// progress arrives as it does for [`start`].
pub fn start_password(
    runtime: &BackgroundRuntime,
    login: String,
    password: String,
    undelete: bool,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    (
        runtime.spawn(with_password(login, password, undelete, report)),
        progress,
    )
}

/// Starts making a Discord account from its register form, then links it.
/// The progress arrives as it does for [`start`], with
/// [`Progress::Refused`] for the form's mistakes.
pub fn start_register(
    runtime: &BackgroundRuntime,
    account: crate::application::NewAccount,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    (runtime.spawn(with_register(account, report)), progress)
}

/// Asks Discord whether a username can be had, after a moment: a check
/// started while typing replaces this one, so only the name typed last is
/// asked about.
pub fn start_username(
    runtime: &BackgroundRuntime,
    name: String,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    (
        runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            let free = match Api::anonymous() {
                Ok(api) => api.username_free(&name).await,
                Err(error) => Err(error),
            };
            if let Err(error) = &free {
                tracing::warn!(error = format!("{error:#}"), "could not check a username");
            }
            let _ = sender.send(Progress::Username {
                name,
                free: free.ok(),
            });
        }),
        progress,
    )
}

/// Sends the register form, showing Discord's captcha when it asks for
/// one, then links the new account with its login.
async fn with_register(account: crate::application::NewAccount, progress: impl Fn(Progress)) {
    use backcord_discord::api::{NewAccount, RegisterRefused};
    let api = match Api::anonymous() {
        Ok(api) => api,
        Err(error) => return progress(Progress::Failed(words(&error))),
    };
    let Some(date_of_birth) = account.date_of_birth() else {
        return progress(Progress::Refused(vec![(
            "date_of_birth".into(),
            "Not a valid date.".into(),
        )]));
    };
    let form = NewAccount {
        email: account.email.trim(),
        display_name: account.display_name.trim(),
        username: account.username.trim(),
        password: account.password.expose(),
        date_of_birth: &date_of_birth,
        consent: account.consent,
    };
    let (api_ref, form_ref) = (&api, &form);
    let sent = captcha::solving(
        |solved| async move {
            api_ref
                .register(
                    form_ref,
                    solved
                        .as_ref()
                        .map(|(captcha, solution)| (captcha, solution.as_str())),
                )
                .await
        },
        |page| progress(Progress::Captcha(page.to_owned())),
    )
    .await;
    match sent {
        Ok(token) => with_login(token, &progress).await,
        Err(error) if error.downcast_ref::<RegisterRefused>().is_some() => {
            let refused = error
                .downcast_ref::<RegisterRefused>()
                .map(|refused| refused.0.clone())
                .unwrap_or_default();
            progress(Progress::Refused(refused));
        }
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not make a Discord account"
            );
            progress(Progress::Failed(words(&error)));
        }
    }
}

/// Finishes a sign-in that wanted a two-factor code: with `code`, or with
/// none with the passkey whose request `passkey` is.
/// `sms` and `texted` are the step's ([`Progress::Mfa`]): with `texted`,
/// `code` is the one Discord texted.
pub fn start_mfa(
    runtime: &BackgroundRuntime,
    step: MfaStep,
    code: Option<String>,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    (runtime.spawn(with_mfa(step, code, report)), progress)
}

/// A sign-in's two-factor step, as [`Progress::Mfa`] gave it, to send a
/// code or passkey on: the ticket, the passkey's request when the account
/// has one, whether it can be texted and where it was, whether it has an
/// authenticator app, and the sign-in's instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MfaStep {
    pub ticket: String,
    pub passkey: Option<String>,
    pub sms: bool,
    pub texted: Option<String>,
    pub totp: bool,
    pub instance: Option<String>,
}

impl MfaStep {
    /// The step again, as it comes back to try once more.
    fn again(self, error: Option<String>) -> Progress {
        Progress::Mfa {
            ticket: self.ticket,
            passkey: self.passkey,
            error,
            sms: self.sms,
            texted: self.texted,
            totp: self.totp,
            instance: self.instance,
        }
    }
}

/// Has Discord text the two-factor code for a sign-in's `ticket`, as its
/// "Receive auth code via SMS" does; the step comes back saying where it
/// went, partly hidden, or what went wrong.
pub fn start_mfa_sms(
    runtime: &BackgroundRuntime,
    step: MfaStep,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    let task = runtime.spawn(async move {
        let texted = async { Api::anonymous()?.send_mfa_sms(&step.ticket).await }.await;
        let (texted, error) = match texted {
            Ok(phone) => (Some(phone), None),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "Discord didn't text the code");
                (None, Some(words(&error)))
            }
        };
        report(
            MfaStep {
                sms: true,
                // The code texted before still works.
                texted: texted.or(step.texted),
                ..step
            }
            .again(error),
        );
    });
    (task, progress)
}

/// Starts signing in with a passkey alone, as Discord's login page's "Sign
/// in with passkey" does. The progress arrives as it does for [`start`].
pub fn start_passkey(
    runtime: &BackgroundRuntime,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    (runtime.spawn(with_passkey(report)), progress)
}

/// Whether this build can sign in with a passkey: on Windows.
pub fn passkeys() -> bool {
    webauthn::AVAILABLE
}

/// Signs in with a password, showing Discord's captcha when it asks for
/// one, then links the account the login belongs to.
async fn with_password(
    login: String,
    password: String,
    undelete: bool,
    progress: impl Fn(Progress),
) {
    sign_in_password(login, password, undelete, None, progress).await;
}

/// [`with_password`], once more after the login location was confirmed:
/// `confirmed` is none on a first try, and after a confirmation what went
/// wrong with it, if anything. Discord asking for the location again then
/// says why, rather than showing the same screen as if nothing happened.
async fn sign_in_password(
    login: String,
    password: String,
    undelete: bool,
    confirmed: Option<Option<String>>,
    progress: impl Fn(Progress),
) {
    let api = match Api::anonymous() {
        Ok(api) => api,
        Err(error) => return progress(Progress::Failed(words(&error))),
    };
    let (api_ref, login_ref, password_ref) = (&api, &login, &password);
    let sent = captcha::solving(
        |solved| async move {
            api_ref
                .password_login(
                    login_ref,
                    password_ref,
                    undelete,
                    solved
                        .as_ref()
                        .map(|(captcha, solution)| (captcha, solution.as_str())),
                )
                .await
        },
        |page| progress(Progress::Captcha(page.to_owned())),
    )
    .await;
    match sent {
        Ok(PasswordLogin::Token(token)) => with_login(token, &progress).await,
        Ok(PasswordLogin::UpdatePassword(token)) => {
            progress(Progress::PasswordOutdated);
            with_login(token, &progress).await;
        }
        Ok(PasswordLogin::Mfa {
            ticket,
            webauthn,
            sms,
            totp,
            instance,
        }) => progress(Progress::Mfa {
            ticket,
            passkey: webauthn,
            error: None,
            sms,
            texted: None,
            totp,
            instance,
        }),
        Err(error) if error.downcast_ref::<AccountDisabled>().is_some() => {
            let scheduled = error
                .downcast_ref::<AccountDisabled>()
                .is_some_and(|disabled| disabled.scheduled);
            progress(Progress::Disabled {
                login,
                password: Secret::new(password),
                scheduled,
            });
        }
        Err(error) if error.downcast_ref::<LoginVerification>().is_some() => {
            let phone = error
                .downcast_ref::<LoginVerification>()
                .is_some_and(|needed| needed.phone);
            let error = match confirmed {
                None => None,
                Some(None) => Some(LOCATION_AGAIN.to_owned()),
                Some(Some(error)) => Some(error),
            };
            progress(Progress::Location {
                phone: phone.then(|| phone_number(&login)),
                login,
                password: Secret::new(password),
                error,
                sent: false,
            });
        }
        Err(error) if error.downcast_ref::<Suspended>().is_some() => {
            suspended(&error, &progress).await;
        }
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "could not sign in to Discord");
            let invalid = error
                .downcast_ref::<backcord_discord::api::InvalidLogin>()
                .is_some()
                || error.to_string().contains("or password is invalid");
            progress(Progress::Failed(if invalid {
                crate::application::INVALID_LOGIN.to_owned()
            } else {
                words(&error)
            }));
        }
    }
}

/// Sends the two-factor code, or without one has Windows sign the
/// passkey's request and sends that, then links the account. A code or
/// passkey Discord refuses, or a cancelled passkey, leaves the ticket to
/// try again with.
async fn with_mfa(step: MfaStep, code: Option<String>, progress: impl Fn(Progress)) {
    let sent = async {
        let api = Api::anonymous()?;
        let (ticket, instance) = (&step.ticket, step.instance.as_deref());
        match &code {
            Some(code) if step.texted.is_some() => api.sms_login(ticket, code, instance).await,
            Some(code) => api.mfa_login(ticket, code, instance).await,
            None => {
                let options = step
                    .passkey
                    .as_deref()
                    .context("Discord didn't offer a passkey for this sign-in.")?;
                tracing::info!("asking Windows to sign the passkey's two-factor request");
                let credential = webauthn::sign(options).await?;
                tracing::info!("Windows signed it; sending it to Discord");
                api.webauthn_login(ticket, &credential, instance).await
            }
        }
    }
    .await;
    match sent {
        Ok(token) => with_login(token, &progress).await,
        Err(error) if error.downcast_ref::<Suspended>().is_some() => {
            suspended(&error, &progress).await;
        }
        // The ticket outlived the sign-in: no code works on it, so the
        // sign-in begins again, as Discord's client sends it back to the
        // form.
        Err(error)
            if backcord_discord::api::code(&error)
                .is_some_and(|code| MFA_TICKET_GONE.contains(&code)) =>
        {
            tracing::warn!(
                error = format!("{error:#}"),
                "the two-factor ticket expired"
            );
            progress(Progress::Failed(SESSION_EXPIRED.to_owned()));
        }
        // A texted code refused leaves the step on the texted code, so
        // another try goes the same way.
        Err(error) => progress(step.again(Some(words(&error)))),
    }
}

/// Discord's codes for a two-factor ticket it no longer knows: "Invalid
/// two-factor auth ticket" and an expired two-factor session.
const MFA_TICKET_GONE: [u64; 2] = [60006, 60009];

/// What a sign-in that outlived its ticket says, back on the form.
pub const SESSION_EXPIRED: &str = "Your login session expired. Log in again.";

/// Signs in with a passkey alone: Discord starts it with a request that
/// names no key, Windows signs it with one of the person's, and Discord
/// trades that for the login; then the account links. Discord's captcha
/// shows when it asks for one, as the password's sign-in does.
async fn with_passkey(progress: impl Fn(Progress)) {
    let api = match Api::anonymous() {
        Ok(api) => api,
        Err(error) => return progress(Progress::Failed(words(&error))),
    };
    let api_ref = &api;
    let started = captcha::solving(
        |solved| async move {
            api_ref
                .passwordless_start(
                    solved
                        .as_ref()
                        .map(|(captcha, solution)| (captcha, solution.as_str())),
                )
                .await
        },
        |page| progress(Progress::Captcha(page.to_owned())),
    )
    .await;
    tracing::info!(
        started = started.is_ok(),
        "Discord's passkey sign-in started"
    );
    let signed = match started {
        Ok(started) => webauthn::sign(&started.challenge)
            .await
            .map(|credential| (started, credential)),
        Err(error) => Err(error),
    };
    let (started, credential) = match signed {
        Ok(signed) => signed,
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not sign in to Discord with a passkey"
            );
            return progress(Progress::Failed(words(&error)));
        }
    };
    tracing::info!("Windows signed the passkey sign-in; sending it to Discord");
    let (started_ref, credential_ref) = (&started, &credential);
    let sent = captcha::solving(
        |solved| async move {
            api_ref
                .passwordless_finish(
                    started_ref,
                    credential_ref,
                    solved
                        .as_ref()
                        .map(|(captcha, solution)| (captcha, solution.as_str())),
                )
                .await
        },
        |page| progress(Progress::Captcha(page.to_owned())),
    )
    .await;
    match sent {
        Ok(token) => with_login(token, &progress).await,
        Err(error) if error.downcast_ref::<Suspended>().is_some() => {
            suspended(&error, &progress).await;
        }
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "Discord didn't take the passkey sign-in"
            );
            progress(Progress::Failed(words(&error)));
        }
    }
}

/// The phone number a login is, as Discord's phone endpoints take it: with no
/// spaces or dashes.
fn phone_number(login: &str) -> String {
    login
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '+')
        .collect()
}

/// What an error says to a person. A wait Discord asks for says it in
/// minutes once it's long, with the way that doesn't wait (a sign-in held
/// back on `/auth/login` can be for an hour, and "Try again in 3600 s"
/// read as a failure with no way forward); a captcha BACKCORD can't show
/// says to use the QR code, which Discord's app on the phone confirms.
fn words(error: &anyhow::Error) -> String {
    if let Some(wait) = backcord_discord::api::slow_down(error) {
        return slowed(wait);
    }
    said(error, network::reach())
}

/// [`words`] of an error that isn't a wait, on a network that goes as far
/// as `reach`: what went wrong and what to do about it, never the step of
/// BACKCORD's that failed, which is in the log.
fn said(error: &anyhow::Error, reach: Reach) -> String {
    let words = error.to_string();
    if error.downcast_ref::<captcha::Captcha>().is_none()
        && words.starts_with("Discord asked for a captcha")
    {
        return CAPTCHA_UNSHOWN.to_owned();
    }
    if words.starts_with("Can't reach Discord") {
        return match reach {
            Reach::None => OFFLINE.to_owned(),
            Reach::Local => NO_INTERNET.to_owned(),
            Reach::SignIn => NETWORK_SIGN_IN.to_owned(),
            Reach::Unsure => words,
        };
    }
    if error
        .downcast_ref::<Refused>()
        .is_some_and(|Refused(status)| status.is_server_error())
    {
        return DISCORD_DOWN.to_owned();
    }
    if words.contains("Discord's login service") || words.contains("key to link with") {
        return QR_FAILED.to_owned();
    }
    if words.contains("OS credential store") {
        return STORE_FAILED.to_owned();
    }
    words
}

/// What a sign-in without any network says.
const OFFLINE: &str = "You're offline. Connect to the internet, then try again.";
/// What it says on a network that doesn't reach the internet.
const NO_INTERNET: &str = "This network has no internet right now. Try again once it does.";
/// What it says on a network with a sign-in page of its own.
const NETWORK_SIGN_IN: &str =
    "This network asks you to sign in first. Do that in your browser, then try again.";
/// What a sign-in Discord's servers failed (a 5xx) says.
const DISCORD_DOWN: &str = "Discord is having problems right now. Try again in a few minutes.";
/// What a QR code whose exchange with Discord broke says.
const QR_FAILED: &str = "Something went wrong with the QR code. Try again to get a new one.";
/// What a login the system wouldn't keep, or give back, says.
const STORE_FAILED: &str = "Your system's password store didn't answer, so BACKCORD can't use this login. Unlock it, then try again.";

/// What a sign-in Discord holds back for `wait` says.
pub fn slowed(wait: std::time::Duration) -> String {
    let seconds = wait.as_secs_f64().ceil() as u64;
    if seconds < 120 {
        format!(
            "Discord is holding back sign-ins from this network for a moment. Try again in {seconds} s, or log in with the QR code."
        )
    } else {
        format!(
            "Discord is holding back sign-ins from this network. Try again in {} min, or log in with the QR code.",
            seconds.div_ceil(60)
        )
    }
}

/// What a captcha Discord asked for but BACKCORD can't show says.
pub const CAPTCHA_UNSHOWN: &str = "Discord asked for a check BACKCORD can't show for this sign-in. Log in with the QR code, using Discord's app on your phone.";

/// What text that has no token of Discord's says.
const NOT_THE_EMAILS_LINK: &str = "That isn't the link from Discord's email.";

/// Said after the email's link didn't confirm the location and Discord
/// asks for it again: a link opened elsewhere first is spent.
pub const LOCATION_OPENED: &str = "Discord didn't take that link. Each link works once: if it was opened on another device, use the link in Discord's newest email, or log in with the QR code.";

/// What a login location Discord asks to confirm again, right after it
/// was confirmed, says: a phone hotspot or a mobile network can change the
/// address it signs in from between two tries.
pub const LOCATION_AGAIN: &str = "Discord asked to confirm this location again: your network's address changed, as it can on a phone hotspot. Use the link in Discord's newest email, or log in with the QR code.";

/// Shows a suspended account's violations, read with the token Discord's
/// refusal carried, and optionally what came of a review request.
async fn show_suspension(
    api: &Api,
    token: &str,
    notice: Option<String>,
    error: Option<String>,
    progress: &impl Fn(Progress),
) {
    let standing: Option<Standing> = match api.suspended_safety_hub(token).await {
        Ok(hub) => Some(crate::discord_text::standing(
            backcord_discord::safety_hub::safety_hub(&hub),
        )),
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not read the suspended account's standing"
            );
            None
        }
    };
    progress(Progress::Suspended(Suspension {
        token: Secret::new(token),
        standing,
        notice,
        error,
    }));
}

/// A sign-in Discord refused because the account is suspended.
async fn suspended(error: &anyhow::Error, progress: &impl Fn(Progress)) {
    let Some(Suspended { token }) = error.downcast_ref::<Suspended>() else {
        return;
    };
    match Api::anonymous() {
        Ok(api) => show_suspension(&api, token, None, None, progress).await,
        Err(error) => progress(Progress::Failed(words(&error))),
    }
}

/// Starts one of the sign-in phases that ask for a link, a code or a new
/// password. The progress arrives as it does for [`start`].
pub fn start_step(
    runtime: &BackgroundRuntime,
    step: LinkStep,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    (runtime.spawn(with_step(step, report)), progress)
}

async fn with_step(step: LinkStep, progress: impl Fn(Progress)) {
    let api = match Api::anonymous() {
        Ok(api) => api,
        Err(error) => return progress(Progress::Failed(words(&error))),
    };
    match step {
        LinkStep::Location {
            login,
            password,
            phone,
            text,
        } => {
            let confirmed = async {
                let token = match &phone {
                    Some(phone) => api.verify_phone(phone, text.expose()).await?,
                    None => recovery::parse(&api.email_link(text.expose()).await)
                        .map(|found| found.token)
                        .context(NOT_THE_EMAILS_LINK)?,
                };
                api.authorize_ip(&token).await
            }
            .await;
            match confirmed {
                // Signing in again, as Discord's page does once the location is
                // confirmed.
                Ok(()) => {
                    let password = password.expose().to_owned();
                    sign_in_password(login, password, false, Some(None), progress).await;
                }
                // An email's link that didn't confirm it may have already:
                // opened on the phone, or in a browser, Discord's own page
                // spent its token, and the location is confirmed. The
                // sign-in goes again to see; asked once more, it says what
                // went wrong. A texted code isn't tried so: each sign-in
                // texts a new one, and a mistyped code would spend it.
                Err(error) if phone.is_none() => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "the email's link didn't confirm the location; signing in again to see"
                    );
                    let password = password.expose().to_owned();
                    let said = if error.to_string() == NOT_THE_EMAILS_LINK {
                        NOT_THE_EMAILS_LINK
                    } else {
                        LOCATION_OPENED
                    };
                    sign_in_password(
                        login,
                        password,
                        false,
                        Some(Some(said.to_owned())),
                        progress,
                    )
                    .await;
                }
                Err(error) => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not confirm the login location"
                    );
                    progress(Progress::Location {
                        login,
                        password,
                        phone,
                        error: Some(words(&error)),
                        sent: false,
                    });
                }
            }
        }
        LinkStep::ResendCode { phone } => {
            progress(Progress::Resent(
                api.resend_phone_code(&phone)
                    .await
                    .err()
                    .map(|error| words(&error)),
            ));
        }
        LinkStep::Forgot { login } => with_forgot(&api, login, progress).await,
        LinkStep::Link {
            intent,
            phone,
            text,
        } => with_link(&api, intent, phone, text, progress).await,
        LinkStep::NewPassword {
            kind,
            token,
            password,
        } => {
            let again = |error: Option<String>| {
                Progress::Recover(Recover::NewPassword {
                    kind,
                    token: token.clone(),
                    error,
                })
            };
            match kind {
                PasswordKind::Reset => with_reset(&api, token, password, None, progress).await,
                PasswordKind::Revert => match api
                    .revert_account(token.expose(), password.expose())
                    .await
                {
                    Ok(email) => progress(Progress::Recover(Recover::Done(Done::Reverted(email)))),
                    Err(error) => progress(again(Some(words(&error)))),
                },
            }
        }
        LinkStep::ResetMfa { mfa, code } => {
            let (token, password) = (mfa.token.clone(), mfa.password.clone());
            with_reset(&api, token, password, Some((mfa, code)), progress).await;
        }
        LinkStep::ResetSms { ticket } => progress(Progress::ResetTexted(
            api.send_mfa_sms(ticket.expose())
                .await
                .map_err(|error| words(&error)),
        )),
        LinkStep::Review {
            token,
            violation,
            signal,
            note,
        } => {
            let (notice, error) = match api
                .suspended_request_review(token.expose(), &violation, signal, &note)
                .await
            {
                Ok(()) => (Some("We have received your request.".to_owned()), None),
                Err(error) => (None, Some(words(&error))),
            };
            show_suspension(&api, token.expose(), notice, error, &progress).await;
        }
    }
}

/// Sets the new password (`POST /auth/reset`), with the two-factor code
/// when `answer` has one, showing Discord's captcha when it asks for one,
/// then signs in with the login it gives, as Discord's client does. An
/// account with two-factor authentication asks for its code first; a
/// texted code goes out at once when it's the only way. A code Discord
/// refuses, or a wait it asks for, stays on the code; a token or password
/// it refuses goes back to the new password, which asks for a new ticket.
async fn with_reset(
    api: &Api,
    token: Secret,
    password: Secret,
    answer: Option<(ResetMfa, Secret)>,
    progress: impl Fn(Progress),
) {
    // A passkey is asked for once, before the reset goes: Windows signs
    // Discord's request, and the credential is the code.
    let signed = match &answer {
        Some((mfa, _)) if mfa.method == Some(MfaMethod::Passkey) => {
            let signed = async {
                let options = mfa
                    .passkey
                    .as_deref()
                    .context("Discord didn't offer a passkey for this reset.")?;
                webauthn::sign(options).await
            }
            .await;
            match signed {
                Ok(credential) => Some(Secret::new(credential)),
                Err(error) => {
                    let mut mfa = mfa.clone();
                    mfa.error = Some(words(&error));
                    return progress(Progress::Recover(Recover::Mfa(mfa)));
                }
            }
        }
        _ => None,
    };
    let (token_ref, password_ref, answer_ref, signed_ref) = (&token, &password, &answer, &signed);
    let sent = captcha::solving(
        |solved| async move {
            let mfa = answer_ref.as_ref().and_then(|(mfa, code)| {
                Some(Answer {
                    ticket: mfa.ticket.expose(),
                    method: discord_method(mfa.method?),
                    code: signed_ref.as_ref().unwrap_or(code).expose(),
                })
            });
            api.reset_password(
                token_ref.expose(),
                password_ref.expose(),
                mfa,
                solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str())),
            )
            .await
        },
        |page| progress(Progress::Captcha(page.to_owned())),
    )
    .await;
    match sent {
        Ok(Reset::Token(login)) => with_login(login, &progress).await,
        Ok(Reset::Mfa(required)) => {
            let methods = required.methods.iter().filter_map(|m| method(*m)).collect();
            let mut mfa = ResetMfa::new(
                token,
                password,
                Secret::new(required.ticket),
                methods,
                required.webauthn,
            );
            if mfa.method == Some(MfaMethod::Sms) {
                match api.send_mfa_sms(mfa.ticket.expose()).await {
                    Ok(phone) => mfa.phone = Some(phone),
                    Err(error) => mfa.error = Some(words(&error)),
                }
            }
            progress(Progress::Recover(Recover::Mfa(mfa)));
        }
        Err(error) if error.downcast_ref::<Suspended>().is_some() => {
            suspended(&error, &progress).await;
        }
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "Discord didn't take the new password"
            );
            let form = error
                .downcast_ref::<DiscordError>()
                .is_some_and(|refused| refused.code == INVALID_FORM_BODY);
            progress(Progress::Recover(match answer {
                Some((mut mfa, _)) if !form => {
                    mfa.error = Some(words(&error));
                    Recover::Mfa(mfa)
                }
                _ => Recover::NewPassword {
                    kind: PasswordKind::Reset,
                    token,
                    error: Some(words(&error)),
                },
            }));
        }
    }
}

/// Discord's code for a form it refused, field by field: a reset's token,
/// password or ticket.
const INVALID_FORM_BODY: u64 = 50035;

/// A two-factor method as Discord's endpoints name it.
fn discord_method(method: MfaMethod) -> mfa::Method {
    match method {
        MfaMethod::Passkey => mfa::Method::Webauthn,
        MfaMethod::App => mfa::Method::Totp,
        MfaMethod::Sms => mfa::Method::Sms,
        MfaMethod::Password => mfa::Method::Password,
        MfaMethod::Backup => mfa::Method::Backup,
    }
}

/// A method Discord offers a reset, as BACKCORD names it; a password is no
/// reset's.
fn method(method: mfa::Method) -> Option<MfaMethod> {
    Some(match method {
        mfa::Method::Webauthn => MfaMethod::Passkey,
        mfa::Method::Totp => MfaMethod::App,
        mfa::Method::Sms => MfaMethod::Sms,
        mfa::Method::Backup => MfaMethod::Backup,
        mfa::Method::Password => return None,
    })
}

/// Asks Discord for help with a forgotten password, showing its captcha
/// when it asks for one.
async fn with_forgot(api: &Api, login: String, progress: impl Fn(Progress)) {
    let (api_ref, login_ref) = (api, &login);
    let sent = captcha::solving(
        |solved| async move {
            api_ref
                .forgot_password(
                    login_ref,
                    solved
                        .as_ref()
                        .map(|(captcha, solution)| (captcha, solution.as_str())),
                )
                .await
        },
        |page| progress(Progress::Captcha(page.to_owned())),
    )
    .await;
    let link = |intent, phone| {
        Progress::Recover(Recover::Link {
            intent,
            phone,
            error: None,
            sent: false,
        })
    };
    progress(match sent {
        Ok(Forgot::OneTimeLogin) => link(LinkIntent::OneTimeLogin, None),
        Ok(Forgot::PasswordReset) => link(LinkIntent::Reset, None),
        // A phone number gets a code by text.
        Err(error)
            if error
                .downcast_ref::<LoginVerification>()
                .is_some_and(|needed| needed.phone) =>
        {
            link(LinkIntent::Reset, Some(phone_number(&login)))
        }
        // A phone number whose account can't reset by text, as Discord
        // says it (70009): its email can.
        Err(error) if backcord_discord::api::code(&error) == Some(PHONE_RESET_INELIGIBLE) => {
            Progress::Recover(Recover::Forgot {
                error: Some(PHONE_RESET_REFUSED.into()),
            })
        }
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not ask Discord to reset a password"
            );
            Progress::Recover(Recover::Forgot {
                error: Some(words(&error)),
            })
        }
    });
}

/// Discord's code for an account that can't reset its password by a text
/// to its phone.
const PHONE_RESET_INELIGIBLE: u64 = 70009;
pub const PHONE_RESET_REFUSED: &str =
    "This account can't reset its password by phone. Use its email address instead.";

/// Takes the link or code the person pasted: what it's for decides what
/// goes to Discord.
async fn with_link(
    api: &Api,
    intent: LinkIntent,
    phone: Option<String>,
    text: Secret,
    progress: impl Fn(Progress),
) {
    let fail = |error: String| {
        Progress::Recover(Recover::Link {
            intent,
            phone: phone.clone(),
            error: Some(error),
            sent: false,
        })
    };
    let new_password = |kind, token: String| {
        Progress::Recover(Recover::NewPassword {
            kind,
            token: Secret::new(token),
            error: None,
        })
    };
    if let Some(phone) = &phone {
        match api.verify_phone(phone, text.expose()).await {
            Ok(token) => progress(new_password(PasswordKind::Reset, token)),
            Err(error) => progress(fail(words(&error))),
        }
        return;
    }
    let Some(found) = recovery::parse(&api.email_link(text.expose()).await) else {
        return progress(fail(NOT_THE_EMAILS_LINK.to_owned()));
    };
    let kind = found.kind.or(match intent {
        LinkIntent::Any => None,
        LinkIntent::Reset => Some(Kind::Reset),
        LinkIntent::OneTimeLogin => Some(Kind::OneTimeLogin),
    });
    let Some(kind) = kind else {
        return progress(fail(NOT_THE_EMAILS_LINK.to_owned()));
    };
    let result = match kind {
        Kind::Reset => return progress(new_password(PasswordKind::Reset, found.token)),
        Kind::Revert => return progress(new_password(PasswordKind::Revert, found.token)),
        Kind::OneTimeLogin => match api.one_time_login(&found.token).await {
            Ok(login) => return with_login(login, &progress).await,
            Err(error) => Err(error),
        },
        Kind::Authorize => api
            .authorize_ip(&found.token)
            .await
            .map(|()| Done::Authorized),
        Kind::ReportReview => api
            .report_review(&found.token)
            .await
            .map(|()| Done::Reviewed),
    };
    progress(match result {
        Ok(done) => Progress::Recover(Recover::Done(done)),
        Err(error) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "Discord didn't take an email's link"
            );
            fail(words(&error))
        }
    });
}

/// Links the account a pasted token belongs to, once Discord accepts it.
async fn with_token(token: String, progress: impl Fn(Progress)) {
    checked_login(token, TOKEN_REFUSED, false, progress).await;
}

/// Links the account of a login Discord itself just gave a sign-in (a
/// password's, a two-factor code's, a passkey's, a reset's, a new
/// account's): only Discord refusing it keeps it out. A check that
/// couldn't reach Discord (a hotspot dropping a request, a 5xx, a 429)
/// links it anyway, rather than throwing away a sign-in that took a
/// captcha, an email and a code; the chat connects once Discord answers.
async fn with_login(token: String, progress: impl Fn(Progress)) {
    checked_login(token, LOGIN_ENDED, true, progress).await;
}

/// What a login Discord refuses right after giving it says.
pub const LOGIN_ENDED: &str = "Discord ended this login as soon as it gave it. Log in again.";

/// How long the check waits for Discord's web page, for its build number,
/// before it goes on without: a network that stalls doesn't hold the
/// sign-in on "Logging in..." for good.
const BUILD_NUMBER_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// What a pasted token Discord refuses says.
const TOKEN_REFUSED: &str = "Discord didn't accept that token.";

/// What a saved account whose login Discord no longer takes says: it was
/// logged out, from another device or by Discord, as Discord's client
/// tells it.
pub const SAVED_LOGGED_OUT: &str =
    "This account was logged out. Log in again with its email or phone number and password.";

/// Checks a login with Discord and links it; one Discord refuses says
/// `refused`. An `issued` login, one Discord just gave, links unless
/// Discord refuses it (see [`with_login`]); a credential store that won't
/// keep it links it while BACKCORD runs ([`token::store_signed_in`]).
async fn checked_login(token: String, refused: &str, issued: bool, progress: impl Fn(Progress)) {
    let token = match token::clean(&token) {
        Ok(token) => token,
        Err(error) => return progress(Progress::Failed(words(&error))),
    };
    tracing::info!(
        login = %backcord_discord::token::fingerprint(&token),
        "Discord gave a login; checking it before linking"
    );
    let checked = async {
        let api = Api::new(token.clone())?;
        if tokio::time::timeout(BUILD_NUMBER_WAIT, api.learn_build_number())
            .await
            .is_err()
        {
            tracing::warn!("Discord's page didn't answer in time; going on without it");
        }
        let mut account = None;
        match api.me().await {
            Ok(user) => account = Some(user.id),
            Err(error) if issued && !refused_login(&error) => tracing::warn!(
                error = format!("{error:#}"),
                "couldn't check the login Discord just gave; linking it anyway"
            ),
            Err(error) => return Err(error),
        }
        if issued {
            if !token::store_signed_in(&token)? {
                tracing::warn!("signed in for this run only: the next start asks again");
            }
        } else {
            token::store(&token)?;
        }
        // Discord may have ended its last login: what that kept here, such
        // as drafts and scheduled messages, is this one's.
        token::claim(account.as_deref(), &token);
        Ok(())
    };
    progress(match checked.await {
        Ok(()) => {
            Api::signed_in();
            Progress::Linked
        }
        Err(error) => match error.downcast_ref::<Refused>() {
            Some(Refused(status)) if status.as_u16() == 401 => {
                tracing::warn!(error = format!("{error:#}"), "Discord refused the login");
                Progress::Failed(refused.to_owned())
            }
            _ => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not link Discord by token"
                );
                Progress::Failed(words(&error))
            }
        },
    });
}

/// Whether Discord refused a login itself (a 401), rather than a check of
/// it failing on the way.
fn refused_login(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<Refused>()
        .is_some_and(|Refused(status)| status.as_u16() == 401)
}

/// Links an account, telling `progress` how it goes until it ends.
async fn run(progress: impl Fn(Progress)) {
    let linked = remote_auth::link(|step| {
        progress(match step {
            Step::Code(address) => Progress::Code(address),
            Step::Scanned { name, avatar } => Progress::Scanned { name, avatar },
            Step::Captcha(page) => Progress::Captcha(page),
        });
    })
    .await;
    // As any other sign-in Discord accepted: a credential store that won't
    // keep it links it while BACKCORD runs.
    progress(
        match linked.and_then(|login| token::store_signed_in(&login)) {
            Ok(kept) => {
                if !kept {
                    tracing::warn!("signed in for this run only: the next start asks again");
                }
                Api::signed_in();
                Progress::Linked
            }
            // A ticket Discord no longer takes (spent on a captcha's first
            // try, as from a hotspot or a new network): the code is over, and a
            // new one shows at once rather than an error with a button.
            Err(error)
                if backcord_discord::api::code(&error)
                    == Some(backcord_discord::api::INVALID_REMOTE_AUTH_TICKET) =>
            {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "Discord rejected the QR code's ticket; showing a new code"
                );
                Progress::Expired
            }
            Err(error) => match error.downcast_ref::<Stopped>() {
                Some(Stopped::Expired) => {
                    tracing::warn!("the QR code to link Discord expired or was dropped");
                    Progress::Expired
                }
                Some(Stopped::Cancelled) => {
                    tracing::info!("linking Discord by QR code was cancelled on the phone");
                    Progress::Cancelled
                }
                None => {
                    tracing::warn!(error = format!("{error:#}"), "could not link Discord");
                    Progress::Failed(words(&error))
                }
            },
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one sign-in step against the fake, collecting its progress.
    async fn run(step: LinkStep) -> Vec<Progress> {
        let seen = std::sync::Mutex::new(Vec::new());
        with_step(step, |progress| seen.lock().unwrap().push(progress)).await;
        seen.into_inner().unwrap()
    }

    fn reset(token: &str) -> LinkStep {
        LinkStep::NewPassword {
            kind: PasswordKind::Reset,
            token: Secret::new(token),
            password: Secret::new("a new password"),
        }
    }

    /// A long wait Discord asks a sign-in for is said in minutes, with the
    /// QR code as the way that doesn't wait; a short one in seconds.
    #[test]
    fn a_held_back_sign_in_says_how_long_in_minutes_and_offers_the_qr_code() {
        use std::time::Duration;
        assert_eq!(
            slowed(Duration::from_millis(4200)),
            "Discord is holding back sign-ins from this network for a moment. Try again in 5 s, or log in with the QR code."
        );
        let error = anyhow::Error::new(backcord_discord::api::SlowDown(Duration::from_secs(3000)));
        assert_eq!(
            words(&error),
            "Discord is holding back sign-ins from this network. Try again in 50 min, or log in with the QR code."
        );
    }

    /// A captcha BACKCORD can't show sends the person to the QR code, not
    /// to "the Discord app for now"; one it can show is left to show.
    #[test]
    fn a_captcha_backcord_cannot_show_points_to_the_qr_code() {
        let unshown =
            anyhow::anyhow!("Discord asked for a captcha. Do this in the Discord app for now.");
        assert_eq!(words(&unshown), CAPTCHA_UNSHOWN);
        let shown = anyhow::Error::new(captcha::Captcha {
            sitekey: "key".into(),
            rqdata: None,
            rqtoken: None,
            session_id: None,
        })
        .context("Discord asked for a captcha.");
        assert_eq!(words(&shown), "Discord asked for a captcha.");
    }

    /// A failure says what to do about it: the network's own trouble,
    /// Discord's, and no step of BACKCORD's.
    #[test]
    fn a_failed_sign_in_says_what_to_do() {
        let unreached = anyhow::anyhow!("error sending request").context("Can't reach Discord.");
        assert_eq!(said(&unreached, Reach::Unsure), "Can't reach Discord.");
        assert_eq!(said(&unreached, Reach::None), OFFLINE);
        assert_eq!(said(&unreached, Reach::Local), NO_INTERNET);
        assert_eq!(said(&unreached, Reach::SignIn), NETWORK_SIGN_IN);
        let service = anyhow::anyhow!("Can't reach Discord's login service.");
        assert_eq!(said(&service, Reach::None), OFFLINE);
        for technical in [
            "could not read what Discord's login service sent",
            "could not make a key to link with",
        ] {
            assert_eq!(said(&anyhow::anyhow!(technical), Reach::Unsure), QR_FAILED);
        }
        let store = anyhow::anyhow!("could not save the token in the OS credential store");
        assert_eq!(said(&store, Reach::Unsure), STORE_FAILED);
        // What Discord itself says stays as it is.
        let refused = anyhow::anyhow!("Discord refused: Unknown Account");
        assert_eq!(
            said(&refused, Reach::None),
            "Discord refused: Unknown Account"
        );
    }

    /// An email's link opened on the phone first confirmed the location on
    /// Discord's own page and spent its token: pasted here, Discord refuses
    /// it, and the sign-in goes again and gets in, rather than staying on
    /// the screen that asks for the link.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
    async fn a_location_confirmed_on_the_phone_signs_in_though_its_link_was_spent() {
        // The phone's browser, on Discord's page.
        Api::anonymous()
            .unwrap()
            .authorize_ip("ip-token")
            .await
            .unwrap();
        let progress = run(LinkStep::Location {
            login: "newplace@example.com".into(),
            password: Secret::new("password"),
            phone: None,
            text: Secret::new("https://discord.com/authorize-ip#token=spent-token"),
        })
        .await;
        assert!(
            matches!(progress.as_slice(), [Progress::Linked]),
            "{progress:?}"
        );
    }

    fn two_factor(progress: &[Progress]) -> ResetMfa {
        match progress {
            [Progress::Recover(Recover::Mfa(mfa))] => mfa.clone(),
            other => panic!("not the two-factor step: {other:?}"),
        }
    }

    /// A forgotten password's reset end to end against the fake, as the
    /// sign-in's screens drive it: an account without two-factor
    /// authentication signs in at once; one with it asks for a code, which
    /// an authenticator's, a texted or a backup code gives, a wrong one
    /// staying on the step and an old ticket going back to the password.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs testing/fake_discord.ts and BACKCORD_DISCORD_TEST_SERVER"]
    async fn a_password_reset_signs_in_through_its_two_factor_step() {
        assert!(matches!(
            run(reset("reset-token")).await.as_slice(),
            [Progress::Linked]
        ));
        // An expired token stays on the new password, saying so.
        assert!(matches!(
            run(reset("expired-token")).await.as_slice(),
            [Progress::Recover(Recover::NewPassword {
                error: Some(_),
                ..
            })]
        ));

        let asked = two_factor(&run(reset("mfa-reset-token")).await);
        assert_eq!(
            asked.methods,
            [
                MfaMethod::Passkey,
                MfaMethod::App,
                MfaMethod::Sms,
                MfaMethod::Backup
            ]
        );
        assert_eq!(asked.method, Some(MfaMethod::App));
        let answer = |mfa: &ResetMfa, code: &str| LinkStep::ResetMfa {
            mfa: mfa.clone(),
            code: Secret::new(code),
        };
        // A wrong code stays on the step with Discord's error.
        let wrong = two_factor(&run(answer(&asked, "000000")).await);
        assert!(wrong.error.is_some());
        assert_eq!(wrong.ticket, asked.ticket);
        assert!(matches!(
            run(answer(&asked, "123456")).await.as_slice(),
            [Progress::Linked]
        ));
        // A texted code, once Discord texted it.
        let texted = run(LinkStep::ResetSms {
            ticket: asked.ticket.clone(),
        })
        .await;
        assert!(matches!(
            texted.as_slice(),
            [Progress::ResetTexted(Ok(phone))] if phone == "+*******4567"
        ));
        let sms = ResetMfa {
            method: Some(MfaMethod::Sms),
            ..asked.clone()
        };
        assert!(matches!(
            run(answer(&sms, "135790")).await.as_slice(),
            [Progress::Linked]
        ));
        let backup = ResetMfa {
            method: Some(MfaMethod::Backup),
            ..asked.clone()
        };
        assert!(matches!(
            run(answer(&backup, "12345678")).await.as_slice(),
            [Progress::Linked]
        ));
        // A ticket Discord no longer takes goes back to the new password.
        let old = ResetMfa {
            ticket: Secret::new("old-ticket"),
            ..asked
        };
        assert!(matches!(
            run(answer(&old, "123456")).await.as_slice(),
            [Progress::Recover(Recover::NewPassword {
                error: Some(_),
                ..
            })]
        ));
    }
}
