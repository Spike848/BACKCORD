//! Linking a Discord account by QR code, or by a token the person pastes,
//! beside the chat backend, so a build without Matrix can link before
//! anything else runs. The login goes into the OS credential store; see
//! `backcord_discord::remote_auth`.

use anyhow::Context as _;
use backcord_discord::{
    api::{Api, Forgot, LoginVerification, PasswordLogin, Refused, Suspended},
    captcha,
    recovery::{self, Kind},
    remote_auth::{self, Step, Stopped},
    token,
};
use tokio::sync::mpsc::{self, UnboundedReceiver};

use crate::{
    application::{Done, LinkIntent, LinkStep, PasswordKind, Recover, Secret, Suspension},
    chat::Standing,
    runtime::{BackgroundRuntime, BackgroundTask},
};

/// How linking goes, for [`crate::application::Application::linking`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// The code to show, as the address it carries.
    Code(String),
    /// Someone scanned it, by their username, and confirms on their phone.
    Scanned(String),
    /// Discord wants a captcha solved, on the page at this address.
    Captcha(String),
    /// Discord wants a two-factor code first: the ticket to send it with,
    /// and what was wrong with the last code, when one was tried.
    Mfa {
        ticket: String,
        error: Option<String>,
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
    /// The account is linked and its login saved.
    Linked,
    /// The code expired before anyone confirmed it.
    Expired,
    Failed(String),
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
            Ok(login) => with_token(login, report).await,
            Err(error) => report(Progress::Failed(error.to_string())),
        }
    });
    (task, progress)
}

/// The accounts kept to switch to, the last used first, as the sign-in
/// screen offers them.
pub fn saved_accounts() -> Vec<crate::chat::SavedAccount> {
    token::saved()
        .into_iter()
        .map(|saved| crate::chat::SavedAccount {
            id: saved.id,
            name: saved.name,
            avatar: saved.avatar,
        })
        .collect()
}

/// Starts signing in with an email or phone number and a password. The
/// progress arrives as it does for [`start`].
pub fn start_password(
    runtime: &BackgroundRuntime,
    login: String,
    password: String,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    (
        runtime.spawn(with_password(login, password, report)),
        progress,
    )
}

/// Finishes a sign-in that wanted a two-factor code.
pub fn start_mfa(
    runtime: &BackgroundRuntime,
    ticket: String,
    code: String,
) -> (BackgroundTask<()>, UnboundedReceiver<Progress>) {
    let (sender, progress) = mpsc::unbounded_channel();
    let report = move |step| {
        let _ = sender.send(step);
    };
    (runtime.spawn(with_mfa(ticket, code, report)), progress)
}

/// Signs in with a password, showing Discord's captcha when it asks for
/// one, then links the account the login belongs to.
async fn with_password(login: String, password: String, progress: impl Fn(Progress)) {
    let api = match Api::anonymous() {
        Ok(api) => api,
        Err(error) => return progress(Progress::Failed(error.to_string())),
    };
    let (api_ref, login_ref, password_ref) = (&api, &login, &password);
    let sent = captcha::solving(
        |solved| async move {
            api_ref
                .password_login(
                    login_ref,
                    password_ref,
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
        Ok(PasswordLogin::Token(token)) => with_token(token, &progress).await,
        Ok(PasswordLogin::Mfa { ticket }) => progress(Progress::Mfa {
            ticket,
            error: None,
        }),
        Err(error) if error.downcast_ref::<LoginVerification>().is_some() => {
            let phone = error
                .downcast_ref::<LoginVerification>()
                .is_some_and(|needed| needed.phone);
            progress(Progress::Location {
                phone: phone.then(|| phone_number(&login)),
                login,
                password: Secret::new(password),
                error: None,
                sent: false,
            });
        }
        Err(error) if error.downcast_ref::<Suspended>().is_some() => {
            suspended(&error, &progress).await;
        }
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "could not sign in to Discord");
            let words = error.to_string();
            progress(Progress::Failed(
                if words.contains("or password is invalid") {
                    "E-mail o password errate".to_owned()
                } else {
                    words
                },
            ));
        }
    }
}

/// Sends the two-factor code, then links the account. A code Discord
/// refuses leaves the ticket to try again with.
async fn with_mfa(ticket: String, code: String, progress: impl Fn(Progress)) {
    let sent = async {
        let api = Api::anonymous()?;
        api.mfa_login(&ticket, &code).await
    }
    .await;
    match sent {
        Ok(token) => with_token(token, &progress).await,
        Err(error) if error.downcast_ref::<Suspended>().is_some() => {
            suspended(&error, &progress).await;
        }
        Err(error) => progress(Progress::Mfa {
            ticket,
            error: Some(error.to_string()),
        }),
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

/// What an error says to a person.
fn words(error: &anyhow::Error) -> String {
    error.to_string()
}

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
        Err(error) => progress(Progress::Failed(error.to_string())),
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
        Err(error) => return progress(Progress::Failed(error.to_string())),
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
                    None => recovery::parse(text.expose())
                        .map(|found| found.token)
                        .context("That isn't the link from Discord's email.")?,
                };
                api.authorize_ip(&token).await
            }
            .await;
            match confirmed {
                // Signing in again, as Discord's page does once the location is
                // confirmed.
                Ok(()) => with_password(login, password.expose().to_owned(), progress).await,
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
                PasswordKind::Reset => match api
                    .reset_password(token.expose(), password.expose())
                    .await
                {
                    Ok(PasswordLogin::Token(login)) => with_token(login, &progress).await,
                    // Retrying the reset with the code is not done here.
                    Ok(PasswordLogin::Mfa { .. }) => progress(again(Some(
                        "This account uses two-factor authentication. Finish resetting the password on discord.com."
                            .to_owned(),
                    ))),
                    Err(error) => progress(again(Some(words(&error)))),
                },
                PasswordKind::Revert => match api
                    .revert_account(token.expose(), password.expose())
                    .await
                {
                    Ok(email) => progress(Progress::Recover(Recover::Done(Done::Reverted(email)))),
                    Err(error) => progress(again(Some(words(&error)))),
                },
            }
        }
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
    let Some(found) = recovery::parse(text.expose()) else {
        return progress(fail("That isn't the link from Discord's email.".to_owned()));
    };
    let kind = found.kind.or(match intent {
        LinkIntent::Any => None,
        LinkIntent::Reset => Some(Kind::Reset),
        LinkIntent::OneTimeLogin => Some(Kind::OneTimeLogin),
    });
    let Some(kind) = kind else {
        return progress(fail("That isn't the link from Discord's email.".to_owned()));
    };
    let result = match kind {
        Kind::Reset => return progress(new_password(PasswordKind::Reset, found.token)),
        Kind::Revert => return progress(new_password(PasswordKind::Revert, found.token)),
        Kind::OneTimeLogin => match api.one_time_login(&found.token).await {
            Ok(login) => return with_token(login, &progress).await,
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
    let token = match token::clean(&token) {
        Ok(token) => token,
        Err(error) => return progress(Progress::Failed(error.to_string())),
    };
    let checked = async {
        let api = Api::new(token.clone())?;
        api.learn_build_number().await;
        api.me().await?;
        token::store(&token)
    };
    progress(match checked.await {
        Ok(()) => Progress::Linked,
        Err(error) => match error.downcast_ref::<Refused>() {
            Some(Refused(status)) if status.as_u16() == 401 => {
                Progress::Failed("Discord didn't accept that token.".into())
            }
            _ => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not link Discord by token"
                );
                Progress::Failed(format!("BACKCORD couldn't link Discord: {error}"))
            }
        },
    });
}

/// Links an account, telling `progress` how it goes until it ends.
async fn run(progress: impl Fn(Progress)) {
    let linked = remote_auth::link(|step| {
        progress(match step {
            Step::Code(address) => Progress::Code(address),
            Step::Scanned { name, .. } => Progress::Scanned(name),
            Step::Captcha(page) => Progress::Captcha(page),
        });
    })
    .await;
    progress(match linked.and_then(|login| token::store(&login)) {
        Ok(()) => Progress::Linked,
        Err(error) => match error.downcast_ref::<Stopped>() {
            Some(Stopped::Expired) => Progress::Expired,
            Some(stopped) => Progress::Failed(stopped.to_string()),
            None => {
                tracing::warn!(error = format!("{error:#}"), "could not link Discord");
                Progress::Failed(format!("BACKCORD couldn't link Discord: {error}"))
            }
        },
    });
}
