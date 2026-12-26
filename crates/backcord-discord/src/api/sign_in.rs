//! Signing in and out, making an account and getting one back.

use super::*;

/// What Discord answers a sign-in with an email or phone number and a
/// password: the login itself, or a ticket for the two-factor code it wants
/// first (see [`Api::mfa_login`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasswordLogin {
    Token(String),
    /// Signed in, and Discord wants the password changed before the
    /// account goes on (`required_actions`' `update_password`, for a
    /// password found in a breach), as Discord's client asks next.
    UpdatePassword(String),
    /// Discord wants a second factor: the ticket, and the options of a
    /// passkey's request when the account has one (see [`crate::webauthn`]).
    Mfa {
        ticket: String,
        webauthn: Option<String>,
        /// The account can get its code by text message too, as Discord's
        /// "Receive auth code via SMS" offers ([`Api::send_mfa_sms`]).
        sms: bool,
        /// The account has an authenticator app's codes; without, only
        /// its backup codes, a text or a passkey sign it in.
        totp: bool,
        /// This sign-in, as Discord named it: it goes back with the code,
        /// as Discord's client sends it.
        instance: Option<String>,
    },
}

/// The fingerprint the sign-in under way goes with, and when it was had:
/// see [`Api::fingerprint`].
static SIGN_IN_FINGERPRINT: std::sync::Mutex<Option<(String, std::time::Instant)>> =
    std::sync::Mutex::new(None);

/// How long a sign-in keeps its fingerprint: one left this long is begun
/// again with a new one. A day, as Discord's web client keeps its own until
/// it signs in: a login from a new location is confirmed from an email that
/// may be opened long after, on another device, and the sign-in that goes
/// again then went with a new fingerprint after half an hour, which Discord
/// can take for yet another new device.
const FINGERPRINT_KEPT: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// How many times a sign-in asks for its fingerprint before going without
/// one, and how long apart: on a hotspot the first request of a new
/// connection often fails, and a sign-in without one is refused or sent to
/// a captcha.
const FINGERPRINT_TRIES: u32 = 2;
const FINGERPRINT_RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// A passwordless sign-in Discord started (`POST /auth/passwordless/start`):
/// the ticket that finishes it and the passkey's request, as Discord's
/// options. The fingerprint it went with goes with the finish too.
#[derive(Clone)]
pub struct Passwordless {
    pub ticket: String,
    pub challenge: String,
    fingerprint: Option<String>,
}

/// A new Discord account, as its register form is filled in: the date of
/// birth as `YYYY-MM-DD`, and whether Discord's terms were agreed to.
pub struct NewAccount<'a> {
    pub email: &'a str,
    pub display_name: &'a str,
    pub username: &'a str,
    pub password: &'a str,
    pub date_of_birth: &'a str,
    pub consent: bool,
}

/// What Discord found wrong in a register form, field by field: the
/// field's name as Discord sends it (`email`, `username`, `password`,
/// `date_of_birth`, `global_name`, `consent`, ...) and its own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisterRefused(pub Vec<(String, String)>);

impl RegisterRefused {
    /// The fields of a refusal's `errors`, each with its first message; a
    /// field nested deeper (`date_of_birth.0`) goes by its outer name.
    pub fn from_body(body: &Value) -> Self {
        fn first(value: &Value) -> Option<String> {
            if let Some(message) = value["_errors"][0]["message"].as_str() {
                return Some(message.to_owned());
            }
            value
                .as_object()?
                .iter()
                .filter(|(key, _)| *key != "_errors")
                .find_map(|(_, value)| first(value))
        }
        let fields = body["errors"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(field, value)| Some((field.clone(), first(value)?)))
            .collect();
        Self(fields)
    }
}

impl std::fmt::Display for RegisterRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let words: Vec<&str> = self.0.iter().map(|(_, words)| words.as_str()).collect();
        f.write_str(&words.join(" "))
    }
}

impl std::error::Error for RegisterRefused {}

/// The login in a sign-in's answer.
fn login_token(answer: &Value) -> Result<String> {
    answer["token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .context("Discord didn't hand over the login.")
}

impl std::fmt::Debug for Passwordless {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Passwordless(..)")
    }
}

/// Discord wants a login from a new location confirmed first, by the link
/// it emailed, or by the code it texted to a phone number: see
/// [`Api::authorize_ip`].
#[derive(Debug)]
pub struct LoginVerification {
    /// The login was a phone number, which got a texted code (code 70007);
    /// otherwise an email with a link went out.
    pub phone: bool,
}

impl std::fmt::Display for LoginVerification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Discord wants this login location confirmed")
    }
}

impl std::error::Error for LoginVerification {}

/// Discord holds the account back from signing in: its owner disabled it
/// (code 20013) or asked for it to be deleted (code 20011). The sign-in
/// sent again with `undelete` restores it, as Discord's "Restore Account"
/// does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountDisabled {
    /// It's to be deleted, not only disabled.
    pub scheduled: bool,
}

impl std::fmt::Display for AccountDisabled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.scheduled {
            "This account is scheduled for deletion"
        } else {
            "This account is disabled"
        })
    }
}

impl std::error::Error for AccountDisabled {}

/// Discord suspended the account (a 403 with its `suspended_user_token`),
/// whose token only the Safety Hub's suspended routes take.
pub struct Suspended {
    pub token: String,
}

impl std::fmt::Debug for Suspended {
    /// The token never shows in logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Suspended(..)")
    }
}

impl std::fmt::Display for Suspended {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("This account is suspended")
    }
}

impl std::error::Error for Suspended {}

/// What `POST /auth/reset` answered: the login, or the two-factor
/// confirmation an account with it asks for first, whose ticket and code
/// go with the reset again (see [`Api::reset_password`]).
#[derive(Debug, Clone)]
pub enum Reset {
    Token(String),
    Mfa(mfa::Required),
}

/// The two-factor answer a password reset goes again with: the ticket
/// Discord gave, the method and its code (an authenticator's or a texted
/// six digits, or a backup code).
pub struct ResetMfa<'a> {
    pub ticket: &'a str,
    pub method: mfa::Method,
    pub code: &'a str,
}

/// What `POST /auth/forgot` answered: how the account gets back in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forgot {
    /// A link to set a new password was sent (an email's, or a texted code).
    PasswordReset,
    /// A link that signs in without a password was sent.
    OneTimeLogin,
}

impl Api {
    /// Asks with `token` from now on: Discord refreshed the login to it.
    pub fn relogin(&self, token: &str) {
        tracing::info!(
            from = %crate::token::fingerprint(&self.token()),
            to = %crate::token::fingerprint(token),
            "the login BACKCORD sends changed"
        );
        // Refusals of the login before don't hold for this one.
        self.refusals.relogin();
        token.clone_into(
            &mut self
                .token
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
    }

    /// Trades a remote login's ticket for the login, encrypted with the key
    /// that started it, in base64; see [`crate::remote_auth`]. Discord may
    /// ask for a [`Captcha`] first, and spends the ticket as it does: the
    /// solution goes with the next code's ticket, as `solved`.
    pub async fn remote_auth_login(
        &self,
        ticket: &str,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<String> {
        let body = json!({"ticket": ticket});
        let mut request = self
            .sign_in(Method::POST, "/users/@me/remote-auth/login")
            .await
            // As the login page sends it: Discord's web client trades the
            // ticket from https://discord.com/login, and a trade without
            // the page's origin looks less like it.
            .header(header::ORIGIN, "https://discord.com")
            .header(header::REFERER, "https://discord.com/login");
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        // Once: a captcha's solution isn't sent again.
        let answer = self.json_once(with_json(request, &body)).await?;
        answer["encrypted_token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord didn't hand over the login.")
    }

    /// Signs in with an email or phone number and a password, as Discord's
    /// login page does. Discord may ask for a [`Captcha`] first, whose
    /// solution goes with the next try, and for a two-factor code, which
    /// [`Api::mfa_login`] sends.
    /// With `undelete`, an account its owner disabled or scheduled for
    /// deletion is restored as it signs in ([`AccountDisabled`]).
    pub async fn password_login(
        &self,
        login: &str,
        password: &str,
        undelete: bool,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<PasswordLogin> {
        let body = json!({
            "login": login,
            "password": password,
            "undelete": undelete,
            "login_source": null,
            "gift_code_sku_id": null,
        });
        let mut request = self.sign_in(Method::POST, "/auth/login").await;
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        let answer = self.json_once(with_json(request, &body)).await?;
        if let Some(token) = answer["token"].as_str().filter(|token| !token.is_empty()) {
            let outdated = answer["required_actions"]
                .as_array()
                .is_some_and(|actions| actions.iter().any(|action| action == "update_password"));
            return Ok(if outdated {
                PasswordLogin::UpdatePassword(token.to_owned())
            } else {
                PasswordLogin::Token(token.to_owned())
            });
        }
        if let Some(fields) = answer.as_object() {
            let shape: Vec<String> = fields
                .iter()
                .filter(|(key, _)| {
                    !matches!(key.as_str(), "ticket" | "token" | "login_instance_id")
                })
                .map(|(key, value)| match value {
                    Value::String(text) if text.len() > 40 => {
                        format!("{key}=<{} chars>", text.len())
                    }
                    other => format!("{key}={other}"),
                })
                .collect();
            tracing::info!(answer = shape.join(" "), "Discord's answer to the sign-in");
        }
        match (answer["mfa"].as_bool(), answer["ticket"].as_str()) {
            (Some(true), Some(ticket)) => Ok(PasswordLogin::Mfa {
                ticket: ticket.to_owned(),
                webauthn: answer["webauthn"]
                    .as_str()
                    .filter(|options| !options.is_empty())
                    .map(str::to_owned),
                sms: answer["sms"].as_bool() == Some(true),
                // An answer that doesn't say has the app's codes, as before
                // Discord said.
                totp: answer["totp"].as_bool() != Some(false),
                instance: answer["login_instance_id"]
                    .as_str()
                    .filter(|instance| !instance.is_empty())
                    .map(str::to_owned),
            }),
            _ => bail!("Discord didn't hand over the login."),
        }
    }

    /// Makes a Discord account, as Discord's register page does (`POST
    /// /auth/register`, docs.discord.food's "Register"): the new account's
    /// login comes back. Discord may ask for a [`Captcha`] first, whose
    /// solution goes with the next try; what it finds wrong in the form
    /// comes back as [`RegisterRefused`], field by field.
    pub async fn register(
        &self,
        account: &NewAccount<'_>,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<String> {
        let fingerprint = self.fingerprint().await;
        let form = json!({
            "fingerprint": fingerprint,
            "email": account.email,
            "username": account.username,
            "global_name": (!account.display_name.trim().is_empty())
                .then_some(account.display_name.trim()),
            "password": account.password,
            "date_of_birth": account.date_of_birth,
            "consent": account.consent,
            "invite": null,
            "gift_code_sku_id": null,
            "promotional_email_opt_in": false,
            "unique_username_registration": true,
        });
        let mut request = self.request(Method::POST, "/auth/register");
        if let Some(fingerprint) = &fingerprint {
            request = request.header("X-Fingerprint", fingerprint);
        }
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        let response = self
            // Discord takes a captcha's solution once.
            .send_checked(with_json(request, &form), solved.is_none(), false)
            .await?;
        let status = response.status();
        let answer = body(response, self.stall).await;
        if status.is_success() {
            return login_token(&answer);
        }
        if status == StatusCode::BAD_REQUEST
            && answer["captcha_key"].is_array()
            && let Some(captcha) = Captcha::from_body(&answer)
        {
            return Err(anyhow::Error::new(captcha).context("Discord asked for a captcha."));
        }
        let fields = RegisterRefused::from_body(&answer);
        if !fields.0.is_empty() {
            return Err(anyhow::Error::new(fields));
        }
        Err(refusal(status, &answer))
    }

    /// Whether a username can still be had, asked before an account
    /// exists (`POST /unique-username/username-attempt-unauthed`): Discord
    /// answers whether it's taken.
    pub async fn username_free(&self, username: &str) -> Result<bool> {
        let mut request = self.request(Method::POST, "/unique-username/username-attempt-unauthed");
        if let Some(fingerprint) = self.fingerprint().await {
            request = request.header("X-Fingerprint", fingerprint);
        }
        let answer = self
            .json(with_json(request, &json!({ "username": username })))
            .await?;
        answer["taken"]
            .as_bool()
            .map(|taken| !taken)
            .context("Discord didn't say whether the username is taken.")
    }

    /// Finishes a sign-in that wanted a two-factor code: the six digits of
    /// the authenticator app, or one of the backup codes. The login comes
    /// back.
    /// `instance` is the sign-in's, as [`PasswordLogin::Mfa`] gave it. A
    /// backup code goes without the dash Discord shows it with.
    pub async fn mfa_login(
        &self,
        ticket: &str,
        code: &str,
        instance: Option<&str>,
    ) -> Result<String> {
        let code: String = code
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();
        let kind = if code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()) {
            "totp"
        } else {
            "backup"
        };
        let code = if kind == "backup" {
            code.to_ascii_lowercase()
        } else {
            code
        };
        self.mfa_login_as(kind, ticket, &code, instance).await
    }

    /// Finishes a sign-in that wanted a two-factor code with the one
    /// Discord texted for its ticket ([`Api::send_mfa_sms`]): `POST
    /// /auth/mfa/sms`. The login comes back.
    pub async fn sms_login(
        &self,
        ticket: &str,
        code: &str,
        instance: Option<&str>,
    ) -> Result<String> {
        let code: String = code
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();
        self.mfa_login_as("sms", ticket, &code, instance).await
    }

    /// Finishes a sign-in that wanted a second factor with a passkey, as
    /// Discord's web client does: `POST /auth/mfa/webauthn` with the
    /// credential's JSON as the code ([`crate::webauthn::sign`]). The login
    /// comes back.
    pub async fn webauthn_login(
        &self,
        ticket: &str,
        credential: &str,
        instance: Option<&str>,
    ) -> Result<String> {
        self.mfa_login_as("webauthn", ticket, credential, instance)
            .await
    }

    /// `POST /auth/mfa/{kind}` with the ticket and the code.
    async fn mfa_login_as(
        &self,
        kind: &str,
        ticket: &str,
        code: &str,
        instance: Option<&str>,
    ) -> Result<String> {
        let mut body = json!({
            "code": code,
            "ticket": ticket,
            "login_source": null,
            "gift_code_sku_id": null,
        });
        if let Some(instance) = instance {
            body["login_instance_id"] = json!(instance);
        }
        let request = self
            .sign_in(Method::POST, &format!("/auth/mfa/{kind}"))
            .await;
        let answer = self.json_once(with_json(request, &body)).await?;
        login_token(&answer)
    }

    /// The fingerprint the web client fetches before it signs in and sends
    /// along (`X-Fingerprint`); a sign-in without one can be refused as
    /// invalid. One sign-in keeps one, from its first request to its
    /// login, as Discord asks: a captcha's solution, a second factor and a
    /// confirmed location go with the fingerprint the sign-in began with.
    pub(super) async fn fingerprint(&self) -> Option<String> {
        // Kept while the sign-in goes on: each use keeps it longer.
        if let Some((print, used)) = SIGN_IN_FINGERPRINT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
            .filter(|(_, used)| used.elapsed() < FINGERPRINT_KEPT)
        {
            *used = std::time::Instant::now();
            return Some(print.clone());
        }
        let mut print = None;
        for attempt in 0..FINGERPRINT_TRIES {
            if attempt > 0 {
                tokio::time::sleep(FINGERPRINT_RETRY).await;
            }
            match self.json(self.request(Method::GET, "/experiments")).await {
                Ok(answer) => {
                    print = answer["fingerprint"].as_str().map(str::to_owned);
                    if print.is_some() {
                        break;
                    }
                }
                Err(error) => tracing::warn!(
                    error = format!("{error:#}"),
                    attempt,
                    "could not get a sign-in fingerprint"
                ),
            }
        }
        let print = print?;
        *SIGN_IN_FINGERPRINT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some((print.clone(), std::time::Instant::now()));
        Some(print)
    }

    /// The sign-in that went on ended with a login: the next one takes a
    /// new fingerprint, as Discord's client makes one per sign-in.
    pub fn signed_in() {
        *SIGN_IN_FINGERPRINT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// A request on the way to a login: with no account's token, it goes
    /// with the sign-in's fingerprint (`X-Fingerprint`), as Discord's
    /// client sends it until it's signed in.
    pub(super) async fn sign_in(&self, method: Method, path: &str) -> RequestBuilder {
        let anonymous = self.token().is_empty();
        let fingerprint = if anonymous {
            self.fingerprint().await
        } else {
            None
        };
        let request = self.request(method, path);
        match fingerprint {
            Some(print) => request.header("X-Fingerprint", print),
            None => request,
        }
    }

    /// Starts signing in with a passkey alone, as the login page's "Sign in
    /// with passkey" does: `POST /auth/passwordless/start` gives a ticket
    /// and the passkey's request, which names no key. Discord may ask for a
    /// [`Captcha`] first, whose solution goes with the next try.
    pub async fn passwordless_start(
        &self,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Passwordless> {
        let fingerprint = self.fingerprint().await;
        let mut request = self.request(Method::POST, "/auth/passwordless/start");
        if let Some(fingerprint) = &fingerprint {
            request = request.header("X-Fingerprint", fingerprint);
        }
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        let answer = self
            .json_unless_solved(with_json(request, &json!({})), solved.is_some())
            .await?;
        let ticket = answer["ticket"]
            .as_str()
            .context("Discord didn't start the passkey sign-in.")?
            .to_owned();
        let challenge = match &answer["challenge"] {
            Value::String(options) => options.clone(),
            Value::Object(_) => answer["challenge"].to_string(),
            _ => bail!("Discord didn't start the passkey sign-in."),
        };
        Ok(Passwordless {
            ticket,
            challenge,
            fingerprint,
        })
    }

    /// Finishes a passwordless sign-in with the passkey's credential (its
    /// JSON, [`crate::webauthn::sign`]): `POST /auth/conditional/finish`.
    /// The login comes back. Discord may ask for a [`Captcha`] first.
    pub async fn passwordless_finish(
        &self,
        started: &Passwordless,
        credential: &str,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<String> {
        let body = json!({
            "ticket": started.ticket,
            "credential": credential,
            "login_source": null,
            "gift_code_sku_id": null,
        });
        let mut request = self.request(Method::POST, "/auth/conditional/finish");
        if let Some(fingerprint) = &started.fingerprint {
            request = request.header("X-Fingerprint", fingerprint);
        }
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        let answer = self
            .json_unless_solved(with_json(request, &body), solved.is_some())
            .await?;
        login_token(&answer)
    }

    /// Confirms the login location the email's link, or the phone code's
    /// token, stands for, so the sign-in that wanted it works when sent again:
    /// `POST /auth/authorize-ip`.
    pub async fn authorize_ip(&self, token: &str) -> Result<()> {
        let body = json!({"token": token});
        self.empty(with_json(
            self.sign_in(Method::POST, "/auth/authorize-ip").await,
            &body,
        ))
        .await
    }

    /// The link a person pasted from one of Discord's emails, as the
    /// sign-in reads it: the email's buttons go through Discord's click
    /// tracker (`click.discord.com/ls/click?upn=...`), whose address carries
    /// no token, so the tracker is asked where it leads, without opening
    /// Discord's page itself, and that address comes back. Text that already carries a token, or that isn't
    /// a tracker's link, comes back as it was.
    pub async fn email_link(&self, text: &str) -> String {
        let pasted = text.trim().trim_matches(['<', '>', '"', '\'']);
        if crate::recovery::parse(pasted).is_some() {
            return pasted.to_owned();
        }
        match self.follow_email_link(pasted).await {
            Ok(Some(link)) => {
                tracing::info!("an email's tracked link led to Discord's page");
                link
            }
            Ok(None) => pasted.to_owned(),
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not follow an email's tracked link"
                );
                pasted.to_owned()
            }
        }
    }

    /// Where a tracked link from Discord's emails leads: each redirect's
    /// address, up to a few, until one carries a token.
    async fn follow_email_link(&self, pasted: &str) -> Result<Option<String>> {
        const HOPS: usize = 5;
        let Ok(mut url) = reqwest::Url::parse(pasted) else {
            return Ok(None);
        };
        let http = crate::net::configure(Client::builder())
            .user_agent(client::user_agent())
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(15))
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .context("could not set up HTTPS")?;
        for _ in 0..HOPS {
            if !email_tracker(&url) {
                return Ok(None);
            }
            if !crate::firewall::check(Some("GET"), &url, "Discord API") {
                bail!(crate::firewall::BLOCKED);
            }
            let response = http
                .get(url.clone())
                .send()
                .await
                // The link signs in or resets a password: never in the log.
                .map_err(reqwest::Error::without_url)
                .context("Can't reach Discord.")?;
            let Some(next) = response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
            else {
                return Ok(None);
            };
            let next = url.join(next).context("the email's link led nowhere")?;
            if crate::recovery::parse(next.as_str()).is_some_and(|found| found.kind.is_some()) {
                return Ok(Some(next.into()));
            }
            url = next;
        }
        Ok(None)
    }

    /// Texts a new code to `phone`: `POST /phone-verifications/resend`.
    pub async fn resend_phone_code(&self, phone: &str) -> Result<()> {
        let body = json!({"phone": phone});
        self.empty(with_json(
            self.sign_in(Method::POST, "/phone-verifications/resend")
                .await,
            &body,
        ))
        .await
    }

    /// Asks Discord to help an account that forgot its password, as the
    /// login page's link does: `POST /auth/forgot`. Discord may ask for a
    /// [`Captcha`] first, whose solution goes with the next try.
    pub async fn forgot_password(
        &self,
        login: &str,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Forgot> {
        let mut request = self.sign_in(Method::POST, "/auth/forgot").await;
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        let answer = self
            .json_unless_solved(
                with_json(request, &json!({"login": login})),
                solved.is_some(),
            )
            .await?;
        Ok(match answer["method"].as_str() {
            Some("one_time_login") => Forgot::OneTimeLogin,
            _ => Forgot::PasswordReset,
        })
    }

    /// Sets a new password with the token of the email's link, or of the
    /// phone's code: `POST /auth/reset`. The login comes back, or for an
    /// account with two-factor authentication its ticket and methods: the
    /// same request goes again with `ticket`, `method` and `code` (`mfa`),
    /// after `POST /auth/mfa/sms/send` for a texted code. Discord may ask
    /// for a [`Captcha`] first, whose solution goes with the next try.
    pub async fn reset_password(
        &self,
        token: &str,
        password: &str,
        mfa: Option<ResetMfa<'_>>,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Reset> {
        let mut body = json!({"token": token, "password": password});
        if let Some(ResetMfa {
            ticket,
            method,
            code,
        }) = mfa
        {
            body["ticket"] = json!(ticket);
            body["method"] = json!(method.name());
            body["code"] = json!(code);
        }
        let mut request = self.sign_in(Method::POST, "/auth/reset").await;
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        let answer = self.json_once(with_json(request, &body)).await?;
        if let Some(token) = answer["token"].as_str().filter(|token| !token.is_empty()) {
            return Ok(Reset::Token(token.to_owned()));
        }
        mfa::Required::from_login(&answer)
            .map(Reset::Mfa)
            .context("Discord didn't hand over the login.")
    }

    /// Signs in with the token of a one-time login link, which needs no
    /// password: `POST /auth/one-time-login`. The login comes back.
    pub async fn one_time_login(&self, token: &str) -> Result<String> {
        let body = json!({"ticket": token});
        let answer = self
            .json(with_json(
                self.sign_in(Method::POST, "/auth/one-time-login").await,
                &body,
            ))
            .await?;
        answer["token"]
            .as_str()
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .context("Discord didn't hand over the login.")
    }

    /// Takes back an account whose email was changed, with the token of the
    /// recovery link and a new password: `POST /auth/revert`. The email it
    /// has again comes back; its other logins, phone numbers and
    /// two-factor methods are gone.
    pub async fn revert_account(&self, token: &str, password: &str) -> Result<String> {
        let body = json!({"token": token, "password": password});
        let answer = self
            .json(with_json(self.request(Method::POST, "/auth/revert"), &body))
            .await?;
        Ok(answer["email"].as_str().unwrap_or_default().to_owned())
    }

    /// Asks for a second look at what a report did to the account, with the
    /// token of the email's review link: `POST /reporting/review`.
    pub async fn report_review(&self, token: &str) -> Result<()> {
        let body = json!({"token": token});
        self.json_or_null(with_json(
            self.request(Method::POST, "/reporting/review"),
            &body,
        ))
        .await
        .map(drop)
    }

    /// A suspended account's Safety Hub, with the token its sign-in was
    /// refused with: `POST /safety-hub/suspended/@me`.
    pub async fn suspended_safety_hub(&self, token: &str) -> Result<Value> {
        let body = json!({"token": token});
        self.json(with_json(
            self.request(Method::POST, "/safety-hub/suspended/@me"),
            &body,
        ))
        .await
    }

    /// [`Self::request_review`] for a suspended account:
    /// `PUT /safety-hub/suspended/request-review/{id}`.
    pub async fn suspended_request_review(
        &self,
        token: &str,
        violation: &str,
        signal: u8,
        note: &str,
    ) -> Result<()> {
        let path = format!("/safety-hub/suspended/request-review/{}", encode(violation));
        let body = json!({"token": token, "signal": signal, "user_input": note});
        self.json_or_null(with_json(self.request(Method::PUT, &path), &body))
            .await
            .map(drop)
    }

    /// Ends this login's session on Discord, as signing out of the web client
    /// does. The token stops working.
    pub async fn logout(&self) -> Result<()> {
        let body = json!({"provider": null, "voip_provider": null});
        self.empty(with_json(self.request(Method::POST, "/auth/logout"), &body))
            .await
    }
}

/// Whether a link is one of the click trackers Discord's emails send their
/// buttons through: an HTTPS address on one of Discord's own hosts, or on
/// the mail service's that Discord's emails use.
fn email_tracker(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    url.scheme() == "https"
        && ["discord.com", "discordapp.com", "sendgrid.net"]
            .iter()
            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

#[cfg(test)]
mod tests {
    /// The click trackers Discord's emails send their buttons through are
    /// asked where they lead; any other site's link never is.
    #[test]
    fn only_discords_email_trackers_are_followed() {
        let tracked = |link: &str| super::email_tracker(&reqwest::Url::parse(link).unwrap());
        assert!(tracked("https://click.discord.com/ls/click?upn=abc"));
        assert!(tracked("https://discord.com/authorize-ip"));
        assert!(tracked("https://u123.ct.sendgrid.net/ls/click?upn=abc"));
        assert!(!tracked("http://click.discord.com/ls/click?upn=abc"));
        assert!(!tracked("https://discord.com.evil.example/ls/click"));
        assert!(!tracked("https://evildiscord.com/ls/click"));
        assert!(!tracked("https://example.com/?next=discord.com"));
    }
}
