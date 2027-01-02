//! Discord's HTTP API, called the way the web client calls it.

use std::fmt::Write as _;
use std::sync::RwLock;

use anyhow::{Context, Result, anyhow, bail};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, header};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    captcha::Captcha,
    client,
    limits::{self, Limits, Refusals, Stopped},
    mfa, scheduled_event, search,
};

mod account;
mod apps;
mod billing;
mod calls;
mod channels;
mod client_build;
mod failures;
mod files;
mod invites;
mod messages;
mod people;
mod servers;
mod shopping;
mod sign_in;

pub use failures::{
    DiscordError, INVALID_REMOTE_AUTH_TICKET, InvalidLogin, Lost, Refused, Resting, SlowDown,
    Stalled, TooLarge, Unproved, code, files_refused, forbidden, lasting_refusal, lost,
    may_work_later, resting, slow_down, unanswered,
};
pub use files::{FilePart, Kept, NewFile, Upload, upload_limit};
pub use messages::{NewAnswer, NewPoll, Searched, Sending, Span, VoiceClip};
pub(crate) use servers::sent_reason;
pub use servers::{MAX_BAN_DELETE, MembersSearch};
pub use sign_in::{
    AccountDisabled, Forgot, LoginVerification, NewAccount, PasswordLogin, Passwordless,
    RegisterRefused, Reset, ResetMfa, Suspended,
};

pub(crate) use apps::GameList;
pub(crate) use failures::unposted;
use failures::{Silent, refusal};
use files::broke;
pub(crate) use files::{Went, discard_apart};
pub(crate) use messages::SUPPRESS_NOTIFICATIONS;
use messages::post_body;

const API: &str = "https://discord.com/api/v9";
/// The web client's page, which carries its build number.
const WEB_APP: &str = "https://discord.com/app";
const UNAUTHORIZED: &str = "Discord rejected the login. Link Discord again.";

/// How long [`Api::login_refused`] waits before asking again.
#[cfg(not(test))]
const LOGIN_RECHECK: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(test)]
const LOGIN_RECHECK: std::time::Duration = std::time::Duration::from_millis(10);

/// The most messages one history request returns.
pub const PAGE: usize = 50;
/// How many messages a history request asks for now: [`PAGE`], or more
/// with Better Backreading, up to Discord's most.
static PAGE_NOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(PAGE);

/// How many messages one history request asks for.
pub fn page() -> usize {
    PAGE_NOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// Sets how many messages a history request asks for: [`PAGE`] at least,
/// [`EXPORT_PAGE`], Discord's most, at most.
pub fn set_page(count: usize) {
    PAGE_NOW.store(
        count.clamp(PAGE, EXPORT_PAGE),
        std::sync::atomic::Ordering::Relaxed,
    );
}
/// The most messages one request for a channel's history may ask for,
/// as Export Chat asks a page at a time.
pub const EXPORT_PAGE: usize = 100;

/// How many archived threads a page of a channel's list of threads holds,
/// as Discord's client asks for them.
pub const THREAD_PAGE: u32 = 25;

/// How many bans Bans fetches at a time, as Discord's client does; a
/// batch this full may have more after it.
pub const BANS_PAGE: usize = 1000;

/// How many audit log entries Audit Log fetches at a time, as Discord's
/// client does; a page this full may have older ones.
pub const AUDIT_PAGE: usize = 50;
/// How many posts' messages Discord's client asks a forum for at a time.
pub const POSTS_PER_ASK: usize = 10;

#[derive(Debug, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    /// The avatar's hash, none for the default one.
    #[serde(default)]
    pub avatar: Option<String>,
}

/// The name Discord's apps give a voice message's recording.
pub const VOICE_MESSAGE_FILE: &str = "voice-message.ogg";

/// The most files one message can carry.
pub const MAX_FILES: usize = 10;

/// The most channels one bulk read acknowledgement carries.
pub const ACK_BULK_LIMIT: usize = 100;
/// The most group DMs one bulk leave takes, as Clean Up Inactive Group DMs
/// says.
pub const BULK_LEAVE_MOST: usize = 1000;
/// How long a group DM's invite link lasts, in seconds: a day, as Discord's
/// client asks.
pub const GROUP_INVITE_AGE: u32 = 86_400;

/// How long a download may wait for Discord's next bytes. A connection lost
/// to a network change or sleep sends nothing more, and without a limit its
/// downloads would hold their turns, and every download after them would
/// wait, until BACKCORD closed.
const STALL: std::time::Duration = std::time::Duration::from_secs(20);

/// The most read of an answer: far more than the largest Discord gives, such
/// as the shop's catalog, some 3 MB.
#[cfg(not(test))]
const LARGEST: usize = 64 * 1024 * 1024;
#[cfg(test)]
const LARGEST: usize = 4 * 1024 * 1024;

/// The most read of an answer that refuses, which names each field that's
/// wrong at most.
const LARGEST_REFUSAL: usize = 1024 * 1024;

/// How long anything but a GET may wait for its answer to begin. Discord may
/// be doing it still, so it's far longer than any takes, a large picture
/// over a slow line included: only a connection that died without a word, as
/// through a proxy without HTTP/2's pings, comes to it.
const LONGEST: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// How long a GET may wait for its answer to begin. The connection's pings
/// tell a dead one, not a server that takes the request and says nothing:
/// a channel's messages then loaded until BACKCORD closed. An answer that
/// began may take as long as it needs, while its bytes come.
const SILENCE: std::time::Duration = std::time::Duration::from_secs(30);

pub struct Api {
    http: crate::fresh_http::FreshHttp,
    /// The client files go to Discord's storage with, made for the first.
    uploads: std::sync::OnceLock<crate::fresh_http::FreshHttp>,
    /// Empty without a login; Discord may refresh it in READY.
    token: RwLock<String>,
    /// The API's base URL: Discord's, or the test server's.
    pub(crate) base: String,
    limits: Limits,
    refusals: Refusals,
    /// Downloads going at once, so opening the emoji picker or a busy channel
    /// spreads its pictures out rather than asking for hundreds together.
    downloads: tokio::sync::Semaphore,
    /// [`STALL`], shorter in tests.
    stall: std::time::Duration,
    /// [`SILENCE`], shorter in tests.
    silence: std::time::Duration,
}

/// Whether a request went with a login other than the current one, so its
/// 401 is about a login Discord replaced, not the one in use.
fn replaced_login(sent_with: Option<&str>, current: &str) -> bool {
    sent_with.is_some_and(|sent| !current.is_empty() && sent != current)
}

/// The most files BACKCORD downloads from Discord at once. They share one HTTP/2
/// connection, as a browser's requests to one host do.
const DOWNLOADS: usize = 8;

/// The most redirects a request follows, as reqwest's own.
const REDIRECTS: usize = 10;

/// Whether a request to `first`, redirected on from `from`, goes to `to`:
/// never from HTTPS to HTTP, and one to Discord's API, which carries the
/// login and a two-factor pass, only on the same host.
fn follows(first: &reqwest::Url, from: &reqwest::Url, to: &reqwest::Url) -> bool {
    if from.scheme() == "https" && to.scheme() != "https" {
        return false;
    }
    !first.path().starts_with("/api/")
        || (first.host_str() == to.host_str()
            && first.port_or_known_default() == to.port_or_known_default())
}

/// [`follows`] for the client. A redirect not followed is the answer.
fn redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let previous = attempt.previous();
        if previous.len() > REDIRECTS {
            return attempt.error("too many redirects");
        }
        let goes = match (previous.first(), previous.last()) {
            (Some(first), Some(from)) => follows(first, from, attempt.url()),
            _ => false,
        };
        if goes {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

/// What every client of the account's requests, or a bot's, is made with.
fn connecting(bot: bool) -> reqwest::ClientBuilder {
    let http = if bot {
        crate::net::configure(Client::builder()).user_agent(crate::botlogin::user_agent())
    } else {
        crate::net::configure(Client::builder())
            .user_agent(client::user_agent())
            .cookie_provider(crate::cookies::jar())
    };
    http.redirect(redirects())
        .connect_timeout(std::time::Duration::from_secs(15))
        // Requests to a host share one HTTP/2 connection. While some are
        // waiting, a ping that goes unanswered closes it, so the next
        // request opens a new one rather than waiting on a lost one.
        .http2_keep_alive_interval(std::time::Duration::from_secs(10))
}

impl Api {
    pub fn new(token: String) -> Result<Self> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        // Bot Accounts: a bot's requests say they're a bot's, and carry
        // none of the cookies Discord gave this device's people.
        let bot = crate::botlogin::is_bot(&token);
        let http = crate::fresh_http::FreshHttp::new(move || {
            connecting(bot)
                .http2_keep_alive_timeout(std::time::Duration::from_secs(10))
                // Kept open, and pinged, while nothing is asked, as a browser
                // keeps its connection to Discord: the next channel opened
                // after a quiet spell doesn't wait for a new TCP and TLS
                // handshake.
                .http2_keep_alive_while_idle(true)
                .pool_idle_timeout(std::time::Duration::from_secs(300))
                .build()
                .context("could not set up HTTPS")
        })?;
        let base = match client::test_server() {
            Some(server) => format!("{server}/api/v9"),
            None => API.to_owned(),
        };
        Ok(Self {
            http,
            uploads: std::sync::OnceLock::new(),
            token: RwLock::new(token),
            base,
            limits: Limits::default(),
            refusals: Refusals::default(),
            downloads: tokio::sync::Semaphore::new(DOWNLOADS),
            stall: STALL,
            silence: SILENCE,
        })
    }

    /// Without a login, for linking one.
    pub fn anonymous() -> Result<Self> {
        Self::new(String::new())
    }

    pub(crate) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let request = self.unsigned(method, path);
        let token = self.token();
        if token.is_empty() {
            return request;
        }
        request.header(header::AUTHORIZATION, token.as_str())
    }

    /// A request as [`Self::request`] makes it, without the account's token.
    fn unsigned(&self, method: Method, path: &str) -> RequestBuilder {
        // Only the API gets the client's description, as in the web client;
        // it changes through a run, so each request makes it again. The
        // web client sends its language and time zone with every request
        // too, and a request without them looks less like it.
        // Bot Accounts: a bot's requests describe no client.
        if crate::botlogin::is_bot(&self.token()) {
            return self
                .http
                .now()
                .request(method, format!("{}{path}", self.base))
                .header(header::USER_AGENT, crate::botlogin::user_agent());
        }
        let mut request = self
            .http
            .now()
            .request(method, format!("{}{path}", self.base))
            .header(header::USER_AGENT, client::user_agent());
        for (name, value) in client::client_hints() {
            request = request.header(name, value);
        }
        let request = request
            .header("X-Super-Properties", client::super_properties())
            .header(header::ACCEPT_LANGUAGE, client::ACCEPT_LANGUAGE)
            .header("X-Discord-Locale", client::LOCALE);
        let request = match client::timezone() {
            Some(zone) => request.header("X-Discord-Timezone", zone),
            None => request,
        };
        // A request sent again once confirmed carries what confirmed it.
        match mfa::token() {
            Some(confirmed) => request.header("X-Discord-MFA-Authorization", confirmed),
            None => request,
        }
    }

    fn token(&self) -> std::sync::RwLockReadGuard<'_, String> {
        self.token
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Whether Discord refuses the login itself: asked for the account,
    /// as after another request's 401, it answers 401 too. An answer that
    /// doesn't come says nothing.
    /// Whether Discord refuses the account's login itself, rather than
    /// one request or one connection: `GET /users/@me` answered 401 twice,
    /// two seconds apart. Anything else (an answer, no connection, a
    /// network that answers for Discord once) keeps the login.
    pub(crate) async fn login_refused(&self) -> bool {
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(LOGIN_RECHECK).await;
            }
            let Ok(request) = self.request(Method::GET, "/users/@me").build() else {
                return false;
            };
            let answer = tokio::time::timeout(self.silence, self.http.now().execute(request))
                .await
                .map_err(|_| anyhow::Error::new(Silent))
                .and_then(|sent| sent.map_err(anyhow::Error::from));
            match answer {
                Ok(response) => {
                    let status = response.status();
                    tracing::info!(status = status.as_u16(), attempt, "the login checked");
                    if status != StatusCode::UNAUTHORIZED {
                        return false;
                    }
                }
                Err(error) => {
                    tracing::info!("the login couldn't be checked: {error:#}");
                    return false;
                }
            }
        }
        true
    }

    /// Whether Discord refused so many requests lately that a long job
    /// should wait; see [`Refusals::many`].
    pub(crate) fn often_refused(&self) -> bool {
        self.refusals.many()
    }

    /// The login requests go with now.
    pub(crate) fn login(&self) -> String {
        self.token().clone()
    }

    /// The next part of a file, or none at its end. Discord sending nothing
    /// for [`STALL`] ends the download.
    async fn next_chunk(
        &self,
        response: &mut Response,
    ) -> Result<Option<impl std::ops::Deref<Target = [u8]>>> {
        let chunk = tokio::time::timeout(self.stall, response.chunk())
            .await
            .map_err(|_| Stalled)?
            .context("the download stopped")?;
        crate::data_use::came(chunk.as_ref().map_or(0, |chunk| chunk.len() as u64));
        Ok(chunk)
    }

    /// [`Self::json`], never sent again after a 429: a sign-in's request
    /// may carry a captcha's solution, which Discord takes once, so the
    /// person hears how long to wait instead.
    async fn json_once(&self, request: RequestBuilder) -> Result<Value> {
        let response = self.send_request(request, false).await?;
        understood(response, self.stall).await
    }

    pub(crate) async fn json(&self, request: RequestBuilder) -> Result<Value> {
        let response = self.execute(request).await?;
        understood(response, self.stall).await
    }

    /// Sends a request beside the account's own ([`Self::execute`]), such as
    /// one with an application's token, giving up when its answer doesn't
    /// begin within [`SILENCE`].
    async fn send_beside(&self, request: RequestBuilder) -> Result<Response> {
        tokio::time::timeout(self.silence, request.send())
            .await
            .map_err(|_| Silent)?
            .map_err(|error| error.without_url().into())
    }

    async fn empty(&self, request: RequestBuilder) -> Result<()> {
        self.execute(request).await.map(drop)
    }

    /// [`Self::json`] for a route that may answer 204 with nothing, read as
    /// `null`.
    async fn json_or_null(&self, request: RequestBuilder) -> Result<Value> {
        let response = self.execute(request).await?;
        understood_or_null(response, self.stall).await
    }

    /// [`Self::json_or_null`], sent again after a 429 only when no captcha's
    /// solution goes with it (`solved`): Discord takes a solution once.
    async fn json_unless_solved(&self, request: RequestBuilder, solved: bool) -> Result<Value> {
        let response = self.send_request(request, !solved).await?;
        understood_or_null(response, self.stall).await
    }

    /// Sends a request within Discord's rate limits; see [`crate::limits`].
    /// A 429 means Discord didn't act on it, so it goes once more after the
    /// wait Discord asks for.
    async fn execute(&self, request: RequestBuilder) -> Result<Response> {
        self.send_request(request, true).await
    }

    /// [`Self::execute`], sent again after a 429 only with `again`.
    async fn send_request(&self, request: RequestBuilder, again: bool) -> Result<Response> {
        self.send_checked(request, again, true).await
    }

    /// Sends a purchase once: never again, not even after a 429, and with
    /// Discord's answer whatever its status, for [`crate::shop::outcome`].
    /// A captcha comes back as [`Captcha`], for [`crate::captcha::solving`].
    async fn purchase_once(&self, request: RequestBuilder) -> Result<Value> {
        let response = self.send_checked(request, false, false).await?;
        let status = response.status();
        let answer = body(response, self.stall).await;
        if status.is_success() {
            return Ok(answer);
        }
        if status == StatusCode::BAD_REQUEST
            && answer["captcha_key"].is_array()
            && let Some(captcha) = Captcha::from_body(&answer)
        {
            return Err(anyhow::Error::new(captcha).context("Discord asked for a captcha."));
        }
        Err(anyhow::Error::new(crate::shop::Refusal {
            status: status.as_u16(),
            body: answer,
        }))
    }

    /// [`Self::send_request`]; with `check` false a refusal other than a
    /// 401 or 429 comes back as the response, for the caller to read.
    async fn send_checked(
        &self,
        request: RequestBuilder,
        again: bool,
        check: bool,
    ) -> Result<Response> {
        crate::net::tunnel_opened().await;
        let (client, request) = request.build_split();
        let mut request = request.context("could not build the request")?;
        let route = limits::route(request.method(), request.url().path());
        // Discord refuses a quest's heartbeat from any but its desktop app
        // with a 401 of its own, which says nothing of the login.
        let heartbeat = request.url().path().contains("/quests/")
            && request.url().path().ends_with("/heartbeat");
        // The login this request goes with: a 401 for one Discord already
        // replaced (in READY, say) says nothing of the current one.
        let sent_with = request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let path = request.url().path().to_owned();
        let method = request.method().clone();
        let host = request.url().host_str().unwrap_or_default().to_owned();
        // Hardening's request firewall, with the whole address and method.
        if !crate::firewall::check(Some(method.as_str()), request.url(), "Discord API") {
            bail!(crate::firewall::BLOCKED);
        }
        // Bot Accounts: what only a person's account may ask never leaves.
        let bot = sent_with.as_deref().is_some_and(crate::botlogin::is_bot);
        if bot {
            match crate::botlogin::verdict(method.as_str(), &path) {
                crate::botlogin::Verdict::Send => {}
                crate::botlogin::Verdict::Refuse => {
                    tracing::debug!(
                        %method,
                        path = %crate::devtools::redact_path(&path),
                        "not asked as a bot"
                    );
                    return Err(crate::botlogin::BotOnly.into());
                }
                crate::botlogin::Verdict::Done => {
                    return Ok(Response::from(
                        tokio_tungstenite::tungstenite::http::Response::new("{}"),
                    ));
                }
            }
        }
        let mut retried = !again;
        loop {
            match self.refusals.check() {
                Ok(()) => {}
                Err(Stopped::Unauthorized) => bail!(UNAUTHORIZED),
                Err(Stopped::Refused(wait)) => return Err(Resting(wait).into()),
            }
            if let Err(wait) = self.limits.acquire(&route).await {
                return Err(anyhow::Error::new(SlowDown(wait)));
            }
            let again = if retried { None } else { request.try_clone() };
            let noted = crate::devtools::request(crate::devtools::Request {
                method: request.method().to_string(),
                host: request.url().host_str().unwrap_or_default().to_owned(),
                path: match request.url().query() {
                    Some(query) => format!("{}?{query}", request.url().path()),
                    None => request.url().path().to_owned(),
                },
                request_headers: crate::devtools::headers(
                    request
                        .headers()
                        .iter()
                        .map(|(name, value)| (name.as_str(), value.as_bytes())),
                ),
                request_body: request
                    .body()
                    .and_then(reqwest::Body::as_bytes)
                    .and_then(crate::devtools::body),
                ..crate::devtools::Request::default()
            });
            let started = std::time::Instant::now();
            crate::unsent::going();
            let sending = client.execute(request);
            let patience = if method == Method::GET {
                self.silence
            } else {
                LONGEST
            };
            let response = match tokio::time::timeout(patience, sending).await {
                // Its address may hold a gift's code or a webhook's token.
                Ok(sent) => sent.map_err(|error| anyhow::Error::new(error.without_url())),
                Err(_) => Err(Silent.into()),
            }
            .context("Can't reach Discord.");
            let mut response = match response {
                Ok(response) => response,
                Err(error) => {
                    crate::devtools::answered(noted, |request| {
                        request.millis = Some(started.elapsed().as_millis() as u64);
                        request.error = Some(format!("{error:#}"));
                    });
                    // Asking to read changes nothing, so it goes once more
                    // when a connection long unused, or one of the network
                    // before, broke under it. Anything else may have been
                    // done already.
                    if method == Method::GET
                        && broke(&error)
                        && let Some(next) = again
                    {
                        tracing::debug!(
                            path = %crate::devtools::redact_path(&path),
                            "the connection broke under a request; asking again"
                        );
                        request = next;
                        retried = true;
                        continue;
                    }
                    return Err(error);
                }
            };
            crate::devtools::answered(noted, |request| {
                let header = |name: &str| {
                    response
                        .headers()
                        .get(name)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned)
                };
                request.status = Some(response.status().as_u16());
                request.millis = Some(started.elapsed().as_millis() as u64);
                request.bytes = response.content_length();
                request.bucket = header("x-ratelimit-bucket");
                request.remaining = header("x-ratelimit-remaining");
                request.response_headers = crate::devtools::headers(
                    response
                        .headers()
                        .iter()
                        .map(|(name, value)| (name.as_str(), value.as_bytes())),
                );
            });
            response
                .extensions_mut()
                .insert(crate::devtools::RequestId(noted));
            let status = response.status();
            // For the log, without gifts' codes and tokens.
            let path = crate::devtools::redact_path(&path);
            tracing::info!(
                method = %method,
                host = %host,
                %path,
                status = status.as_u16(),
                ms = started.elapsed().as_millis() as u64,
                "Discord request"
            );
            let linked = !self.token().is_empty();
            if linked {
                self.refusals.answered(status);
            }
            if status == StatusCode::UNAUTHORIZED && linked {
                let body = body(response, self.stall).await;
                // Discord's answer to a login it no longer takes, rather than
                // to one request.
                let current = !replaced_login(sent_with.as_deref(), &self.token());
                tracing::warn!(
                    %path,
                    sent = %sent_with.as_deref().map_or_else(|| "none".to_owned(), crate::token::fingerprint),
                    now = %crate::token::fingerprint(&self.token()),
                    code = %body["code"],
                    message = %body["message"],
                    "Discord answered 401"
                );
                if !current {
                    tracing::info!(
                        "a 401 for a login Discord already replaced; the new one goes on"
                    );
                }
                if body["code"] == 0 && !heartbeat && current && !bot {
                    // One request's 401 may be about that request alone
                    // (some networks' answers come back so): the login is
                    // refused only once Discord refuses the account too.
                    if self.login_refused().await {
                        tracing::warn!("Discord refused the login; BACKCORD stops asking");
                        self.refusals.unauthorized();
                    } else {
                        tracing::warn!(
                            %path,
                            "a 401 for one request while the login still works; BACKCORD goes on"
                        );
                    }
                }
                return Err(refusal(status, &body));
            }
            if status != StatusCode::TOO_MANY_REQUESTS {
                crate::unsent::answered();
                self.limits.update(&route, response.headers());
                if !check {
                    return Ok(response);
                }
                return checked(response, self.stall, &method, &path).await;
            }
            crate::unsent::refused();
            let headers = response.headers().clone();
            let body = body(response, self.stall).await;
            self.limits.limited(&route, &headers, &body);
            let Some(next) = again else {
                // A 429 without Discord's JSON says the wait in its header.
                let mut body = body;
                if body["retry_after"].as_f64().is_none()
                    && let Some(asked) = headers
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.trim().parse::<f64>().ok())
                {
                    if !body.is_object() {
                        body = json!({});
                    }
                    body["retry_after"] = json!(asked);
                }
                return Err(refusal(status, &body));
            };
            tracing::warn!(
                route,
                "Discord limited a request; sending it again after the wait"
            );
            request = next;
            retried = true;
        }
    }
}

/// Turns Discord's refusals into errors a person can act on. One new for its
/// route, `method` on `path`, goes among what Discord changed.
async fn checked(
    response: Response,
    stall: std::time::Duration,
    method: &Method,
    path: &str,
) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = body(response, stall).await;
    crate::changes::refused(method.as_str(), path, status.as_u16(), &body);
    Err(refusal(status, &body))
}

/// The JSON of an answer. One that isn't goes among what Discord changed, by
/// its route.
async fn understood(mut response: Response, stall: std::time::Duration) -> Result<Value> {
    let body = read_bytes(&mut response, stall)
        .await
        .context("could not read Discord's answer")?;
    understand(response.url().path(), &body)
}

/// [`understood`], with an answer of nothing read as `null`.
async fn understood_or_null(mut response: Response, stall: std::time::Duration) -> Result<Value> {
    let body = read_bytes(&mut response, stall)
        .await
        .context("could not read Discord's answer")?;
    if body.is_empty() {
        return Ok(Value::Null);
    }
    understand(response.url().path(), &body)
}

/// The JSON in `body`, which `path` answered.
fn understand(path: &str, body: &[u8]) -> Result<Value> {
    serde_json::from_slice(body)
        .inspect_err(|_| crate::changes::unreadable_answer(path))
        .context("could not understand Discord's answer")
}

/// The error of an answer from `route`, as `changes` writes routes, that isn't
/// a list, or whose `field` isn't: `found` is what's there, if anything is.
fn not_a_list(
    route: &'static str,
    field: Option<&'static str>,
    found: Option<&Value>,
) -> anyhow::Error {
    crate::changes::not_a_list(route, field, found);
    anyhow!("could not understand Discord's answer")
}

/// An answer's bytes, noted for Devtools with the request they answer:
/// refusals too, which are when the body matters most. One that stops for
/// `stall` gives up: HTTP/1.1, as through some proxies, has no ping to tell
/// that its connection died, and a channel then loaded until BACKCORD closed.
/// One over [`LARGEST`], or [`LARGEST_REFUSAL`], is left there.
async fn noted_bytes(mut response: Response, stall: std::time::Duration) -> Result<bytes::Bytes> {
    read_bytes(&mut response, stall).await
}

/// [`noted_bytes`], leaving the answer to its caller for its address.
async fn read_bytes(response: &mut Response, stall: std::time::Duration) -> Result<bytes::Bytes> {
    let noted = response
        .extensions()
        .get::<crate::devtools::RequestId>()
        .copied();
    let limit = if response.status().is_success() {
        LARGEST
    } else {
        LARGEST_REFUSAL
    };
    let mut parts = Vec::new();
    let mut size = 0;
    loop {
        let next = crate::file_fetch::part(response, size, limit);
        let part = match tokio::time::timeout(stall, next)
            .await
            .map_err(|_| Silent)?
        {
            Ok(Some(part)) => part,
            Ok(None) => break,
            // As itself: [`lost`] and [`may_work_later`] know it by that.
            Err(crate::file_fetch::Unread::Failed(error)) => return Err(error.into()),
            Err(large) => return Err(large.into()),
        };
        size += part.len();
        crate::data_use::came(part.len() as u64);
        parts.push(part);
    }
    let body = match parts.pop() {
        Some(only) if parts.is_empty() => only,
        Some(last) => {
            parts.push(last);
            parts.concat().into()
        }
        None => bytes::Bytes::new(),
    };
    if let Some(crate::devtools::RequestId(noted)) = noted {
        crate::devtools::answered(noted, |request| {
            request.bytes = Some(body.len() as u64);
            request.response_body = crate::devtools::body(&body);
        });
    }
    Ok(body)
}

/// An answer's JSON body, or null.
async fn body(response: Response, stall: std::time::Duration) -> Value {
    match noted_bytes(response, stall).await {
        Ok(body) => serde_json::from_slice(&body).unwrap_or_default(),
        Err(_) => Value::Null,
    }
}

/// The X-Context-Properties header Discord's client sends: where an action
/// happened, as base64 JSON.
fn context(place: &str) -> String {
    encoded_context(&json!({"location": place}))
}

/// The X-Context-Properties header of a whole context, for an action whose
/// context says more than where.
fn encoded_context(context: &Value) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(context.to_string())
}

/// A `multipart/form-data` body of text `fields` and a file, given by its
/// name, type and bytes, with its content type.
fn form(fields: &[(&str, &str)], file: (&str, &str, &[u8])) -> (String, Vec<u8>) {
    let boundary = format!("backcord{:016x}", rand::random::<u64>());
    let mut body = Vec::with_capacity(file.2.len() + 512);
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    let (filename, mime, data) = file;
    let filename = filename.replace(['"', '\r', '\n'], "_");
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn with_json(request: RequestBuilder, body: &Value) -> RequestBuilder {
    request
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
}

fn encode(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len() * 3);
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    /// A request to the API stays on its host, over HTTPS; a file's may go
    /// to another.
    #[test]
    fn a_request_with_the_login_is_redirected_on_its_own_host_only() {
        let url = |link: &str| reqwest::Url::parse(link).unwrap();
        let api = url("https://discord.com/api/v9/users/@me");
        let same = url("https://discord.com/api/v10/users/@me");
        assert!(super::follows(&api, &api, &same));
        assert!(!super::follows(
            &api,
            &api,
            &url("https://example.com/api/v9")
        ));
        assert!(!super::follows(
            &api,
            &api,
            &url("http://discord.com/api/v9")
        ));
        assert!(!super::follows(
            &api,
            &same,
            &url("https://discord.com:8443/")
        ));
        let local = url("http://127.0.0.1:9000/api/v9/users/@me");
        assert!(super::follows(
            &local,
            &local,
            &url("http://127.0.0.1:9000/api")
        ));
        let picture = url("https://cdn.discordapp.com/a.png");
        assert!(super::follows(
            &picture,
            &picture,
            &url("https://example.com/a.png")
        ));
        assert!(!super::follows(
            &picture,
            &picture,
            &url("http://example.com/a.png")
        ));
    }

    /// An answer whose connection stays open and sends no more was waited
    /// for until BACKCORD closed.
    #[tokio::test]
    async fn an_answer_that_stops_halfway_gives_up() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = super::Api::anonymous().unwrap();
        api.base = format!("http://{}", listener.local_addr().unwrap());
        api.stall = std::time::Duration::from_millis(200);
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = socket.read(&mut [0; 4096]).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"id\"")
                .await
                .unwrap();
            std::future::pending::<()>().await;
        });
        let asked = api.json(api.request(super::Method::GET, "/x"));
        let error = tokio::time::timeout(std::time::Duration::from_secs(10), asked)
            .await
            .expect("it gives up")
            .unwrap_err();
        assert_eq!(super::lost(&error), Some(super::Lost::Unsure));
    }

    /// An answer that breaks off halfway leaves it unsure whether Discord
    /// did what was asked.
    #[tokio::test]
    async fn an_answer_cut_short_is_lost() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = super::Api::anonymous().unwrap();
        api.base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut chunk = [0; 4096];
            let _ = socket.read(&mut chunk).await.unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"id\"")
                .await
                .unwrap();
        });
        let error = api
            .json(api.request(super::Method::GET, "/x"))
            .await
            .unwrap_err();
        assert_eq!(super::lost(&error), Some(super::Lost::Unsure));
    }

    /// A Discord on this computer that refuses `/x` with a 401 of no code
    /// and answers `/api/users/@me` (the login's check) with `me`.
    async fn fake_discord(me: u16) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut read = Vec::new();
                while !read.windows(4).any(|end| end == b"\r\n\r\n") {
                    let mut chunk = [0; 4096];
                    let got = socket.read(&mut chunk).await.unwrap();
                    if got == 0 {
                        break;
                    }
                    read.extend_from_slice(&chunk[..got]);
                }
                let head = String::from_utf8_lossy(&read).into_owned();
                let (status, body) = if head.starts_with("GET /api/users/@me ") {
                    (me, r#"{"id":"1","username":"a"}"#)
                } else {
                    (401, r#"{"message":"401: Unauthorized","code":0}"#)
                };
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        format!("http://127.0.0.1:{}/api", address.port())
    }

    /// One request's 401 stops BACKCORD's requests only when Discord
    /// refuses the account too.
    #[tokio::test]
    async fn a_401_stops_the_requests_only_for_a_refused_login() {
        use super::{Api, Method};
        use crate::limits::Stopped;
        for (me, stopped) in [(200, false), (401, true)] {
            let mut api = Api::new("a-person's-login".into()).unwrap();
            api.base = fake_discord(me).await;
            assert!(api.json(api.request(Method::GET, "/x")).await.is_err());
            assert_eq!(
                api.refusals.check() == Err(Stopped::Unauthorized),
                stopped,
                "/users/@me answered {me}"
            );
        }
    }

    #[test]
    fn a_401_for_a_replaced_login_isnt_the_current_ones() {
        use super::replaced_login;
        assert!(
            replaced_login(Some("old"), "new"),
            "sent before READY refreshed it"
        );
        assert!(!replaced_login(Some("new"), "new"));
        assert!(!replaced_login(None, "new"), "sent without a login");
        assert!(!replaced_login(Some("old"), ""), "signed out since");
    }

    #[test]
    fn says_where_actions_happen_as_discords_client_does() {
        // The values Discord's client sends, as discord.py-self records them.
        assert_eq!(
            super::context("User Profile"),
            "eyJsb2NhdGlvbiI6IlVzZXIgUHJvZmlsZSJ9"
        );
        assert_eq!(
            super::context("Friends"),
            "eyJsb2NhdGlvbiI6IkZyaWVuZHMifQ=="
        );
    }

    #[test]
    fn encodes_emoji_for_paths() {
        assert_eq!(super::encode("👍"), "%F0%9F%91%8D");
        assert_eq!(super::encode("pog:5"), "pog%3A5");
    }

    /// A server on this computer that gives `answers` in turn as they are,
    /// each on a connection it then closes; its address, and the requests it
    /// got once it gave them all.
    pub(super) async fn breaks_off(
        answers: Vec<&'static str>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let mut asked = vec![];
            for answer in answers {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = String::new();
                while !request.contains("\r\n\r\n") {
                    let mut chunk = [0; 4096];
                    let got = socket.read(&mut chunk).await.unwrap();
                    assert!(got > 0, "the request was cut short");
                    request.push_str(&String::from_utf8_lossy(&chunk[..got]));
                }
                asked.push(request.to_lowercase());
                socket.write_all(answer.as_bytes()).await.unwrap();
                socket.shutdown().await.unwrap();
            }
            asked
        });
        (base, asked)
    }

    /// A GET Discord took and never answered waited for good. One whose
    /// answer began goes on, however slowly it comes, and what may have been
    /// done waits for its answer.
    #[tokio::test]
    async fn only_a_get_without_an_answer_gives_up() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let silence = std::time::Duration::from_millis(300);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = super::Api::anonymous().unwrap();
        api.base = format!("http://{}", listener.local_addr().unwrap());
        api.silence = silence;
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut asked = [0; 4096];
                    let got = socket.read(&mut asked).await.unwrap();
                    let asked = String::from_utf8_lossy(&asked[..got]).into_owned();
                    if asked.starts_with("GET /silent") {
                        return std::future::pending::<()>().await;
                    }
                    if asked.starts_with("POST") {
                        tokio::time::sleep(silence * 2).await;
                    }
                    let head =
                        b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{";
                    socket.write_all(head).await.unwrap();
                    tokio::time::sleep(silence * 2).await;
                    socket.write_all(b"}").await.unwrap();
                });
            }
        });
        let asked = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            api.json(api.request(super::Method::GET, "/silent")),
        );
        let error = asked.await.expect("it waits for good").unwrap_err();
        assert_eq!(error.to_string(), "Can't reach Discord.");
        assert_eq!(super::lost(&error), Some(super::Lost::Unsure));
        assert!(super::may_work_later(&error));
        for method in [super::Method::GET, super::Method::POST] {
            api.json(api.request(method, "/slow")).await.unwrap();
        }
    }

    /// Stopped while Discord's limits hold it, a request never goes; one
    /// that went keeps its answer.
    #[tokio::test]
    async fn a_request_stopped_in_its_wait_is_never_sent() {
        use crate::unsent::unless_stopped;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = super::Api::anonymous().unwrap();
        api.base = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        tokio::spawn({
            let asked = asked.clone();
            async move {
                loop {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let mut request = [0; 4096];
                    let _ = socket.read(&mut request).await.unwrap();
                    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                    let answer =
                        b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{}";
                    socket.write_all(answer).await.unwrap();
                }
            }
        });
        // Stopped at once, it was on its way already.
        let sent = api.json(api.request(super::Method::POST, "/x"));
        assert!(unless_stopped(sent, &|| true).await.unwrap().is_ok());
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        let route = super::limits::route(&super::Method::POST, "/x");
        api.limits.limited(
            &route,
            &reqwest::header::HeaderMap::new(),
            &serde_json::json!({"retry_after": 30.0}),
        );
        let held = api.json(api.request(super::Method::POST, "/x"));
        let stopped = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            unless_stopped(held, &|| true),
        );
        assert!(stopped.await.expect("it ends at once").is_none());
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// An answer without end filled the memory. A refusal's status still
    /// says what it refused.
    #[tokio::test]
    async fn an_answer_without_end_is_left_at_the_limit() {
        use crate::file_fetch::{Unread, endless_at, ends};
        let mut api = super::Api::anonymous().unwrap();
        api.base = endless_at("200 OK").await;
        let error = ends(api.json(api.request(super::Method::POST, "/x")))
            .await
            .unwrap_err();
        assert!(
            matches!(error.downcast_ref(), Some(Unread::TooLarge)),
            "{error:#}"
        );
        // Discord took what it answered, and asking again brings the same.
        assert_eq!(super::lost(&error), Some(super::Lost::Unsure));
        assert!(!super::may_work_later(&error));

        api.base = endless_at("400 Bad Request").await;
        let error = ends(api.json(api.request(super::Method::GET, "/x")))
            .await
            .unwrap_err();
        assert!(super::lasting_refusal(&error), "{error:#}");
    }

    /// Reading goes once more when its connection breaks before an answer;
    /// what may have been done already doesn't.
    #[tokio::test]
    async fn only_reading_goes_again_when_the_connection_breaks() {
        let answer = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}";
        let mut api = super::Api::anonymous().unwrap();
        let (base, asked) = breaks_off(vec!["", answer]).await;
        api.base = base;
        api.json(api.request(super::Method::GET, "/x"))
            .await
            .unwrap();
        assert_eq!(asked.await.unwrap().len(), 2);

        let (base, asked) = breaks_off(vec!["", answer]).await;
        api.base = base;
        let error = api
            .json(api.request(super::Method::POST, "/x"))
            .await
            .unwrap_err();
        assert_eq!(super::lost(&error), Some(super::Lost::Unsure));
        assert!(!asked.is_finished(), "the POST was sent twice");
        asked.abort();
    }

    /// Discord takes a captcha's solution once: a 429 sends the request
    /// again only without one.
    #[tokio::test]
    async fn a_captchas_solution_goes_once() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut read = vec![];
                // The body ends with its JSON's brace.
                while !read.ends_with(b"}") {
                    let mut chunk = [0; 4096];
                    let got = socket.read(&mut chunk).await.unwrap();
                    assert!(got > 0, "the request was cut short");
                    read.extend_from_slice(&chunk[..got]);
                }
                count.fetch_add(1, Ordering::Relaxed);
                let body = r#"{"message":"Slow down","retry_after":0.01,"global":false}"#;
                let answer = format!(
                    "HTTP/1.1 429 Too Many Requests\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        let mut api = super::Api::anonymous().unwrap();
        api.base = format!("http://{address}/api/v9");
        let captcha = crate::captcha::Captcha::from_body(&serde_json::json!({
            "captcha_key": ["captcha-required"],
            "captcha_service": "hcaptcha",
            "captcha_sitekey": "site",
        }))
        .unwrap();
        let context = serde_json::json!({});
        let solved = Some((&captcha, "solution"));
        assert!(
            api.accept_invite("code", "session", &context, solved)
                .await
                .is_err()
        );
        assert_eq!(asked.load(Ordering::Relaxed), 1);
        assert!(
            api.accept_invite("code", "session", &context, None)
                .await
                .is_err()
        );
        assert_eq!(asked.load(Ordering::Relaxed), 3);
    }

    /// What reaches the server when a tag is chosen and when it's taken off.
    #[tokio::test]
    async fn a_server_tag_goes_to_its_own_endpoint() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = tokio::spawn(async move {
            let mut requests = vec![];
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut read = vec![];
                let (head, body) = loop {
                    let mut chunk = [0; 4096];
                    let got = socket.read(&mut chunk).await.unwrap();
                    read.extend_from_slice(&chunk[..got]);
                    let text = String::from_utf8_lossy(&read).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length: ")?
                                .parse::<usize>()
                                .ok()
                        })
                        .unwrap_or_default();
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                };
                socket
                    .write_all(b"HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n")
                    .await
                    .unwrap();
                let line = head.lines().next().unwrap().to_owned();
                let body: serde_json::Value = serde_json::from_str(&body).unwrap();
                requests.push((line, body));
            }
            requests
        });
        let mut api = super::Api::anonymous().unwrap();
        api.base = format!("http://{address}/api/v9");
        api.set_server_tag(Some("9")).await.unwrap();
        api.set_server_tag(None).await.unwrap();
        let line = "PUT /api/v9/users/@me/clan HTTP/1.1".to_owned();
        assert_eq!(
            requests.await.unwrap(),
            [
                (
                    line.clone(),
                    serde_json::json!({"identity_guild_id": "9", "identity_enabled": true})
                ),
                (
                    line,
                    serde_json::json!({"identity_guild_id": null, "identity_enabled": false})
                ),
            ]
        );
    }

    /// A Discord on this computer that gives `answers` in turn, each a
    /// status line's end, extra headers and a body; and what it was asked,
    /// the lines before each request's headers.
    async fn answers(
        answers: &'static [(&'static str, &'static str, &'static str)],
    ) -> (super::Api, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = tokio::spawn({
            let base = base.clone();
            async move {
                let mut asked = vec![];
                for (status, headers, body) in answers {
                    let (mut socket, _) = listener.accept().await.unwrap();
                    let mut read = vec![];
                    let line = loop {
                        let mut chunk = [0; 4096];
                        let got = socket.read(&mut chunk).await.unwrap();
                        assert!(got > 0, "the request was cut short");
                        read.extend_from_slice(&chunk[..got]);
                        let text = String::from_utf8_lossy(&read).into_owned();
                        let Some((head, body)) = text.split_once("\r\n\r\n") else {
                            continue;
                        };
                        let length = head
                            .lines()
                            .find_map(|line| {
                                line.to_lowercase()
                                    .strip_prefix("content-length: ")?
                                    .parse::<usize>()
                                    .ok()
                            })
                            .unwrap_or_default();
                        if body.len() >= length {
                            break head.lines().next().unwrap().to_owned();
                        }
                    };
                    asked.push(line.trim_end_matches(" HTTP/1.1").to_owned());
                    let body = body.replace("{base}", &base);
                    let answer = format!(
                        "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    socket.write_all(answer.as_bytes()).await.unwrap();
                }
                asked
            }
        });
        let mut api = super::Api::anonymous().unwrap();
        api.base = base;
        (api, asked)
    }

    /// A field of another type, one gone, an answer that isn't JSON and a
    /// route that's no more are noted by their route, without the ids.
    #[tokio::test]
    async fn answers_discord_changed_are_noted_by_route_and_type() {
        crate::changes::on_this_thread_alone();
        let (api, _asked) = answers(&[
            ("200 OK", "", r#"{"id": 987654321987654321, "name": "zoe"}"#),
            ("200 OK", "", r#"{"recipients": ["zoe"]}"#),
            ("200 OK", "", r#"{"messages": ["hello there"]}"#),
            ("200 OK", "", "<p>hello there</p>"),
            (
                "404 Not Found",
                "",
                r#"{"message": "404: Not Found", "code": 0}"#,
            ),
            (
                "404 Not Found",
                "",
                r#"{"message": "Unknown Channel", "code": 10003}"#,
            ),
        ])
        .await;
        let user = "123456789012345678";
        api.open_dm(user).await.unwrap_err();
        api.open_dm(user).await.unwrap_err();
        for _ in 0..4 {
            api.messages(user, super::Span::Latest).await.unwrap_err();
        }
        let changes = crate::changes::list();
        let mut noted: Vec<String> = changes.iter().map(|change| change.what.detail()).collect();
        noted.sort();
        assert_eq!(
            noted,
            [
                "/channels/:x/messages",
                "/channels/:x/messages: whole answer, list -> object",
                "/users/@me/channels: id, text -> missing",
                "/users/@me/channels: id, text -> number",
                "GET /channels/:x/messages: 404, code 0",
            ]
        );
        let kept = serde_json::to_string(&changes).unwrap();
        for value in [user, "987654321", "zoe", "hello", "Not Found"] {
            assert!(!kept.contains(value), "{value} in {kept}");
        }
    }

    /// A list that's gone, one that's null and one of another type are told
    /// apart, on each route that has its list in a field.
    #[tokio::test]
    async fn a_list_gone_isnt_a_null_one() {
        crate::changes::on_this_thread_alone();
        let (api, _asked) = answers(&[
            ("200 OK", "", "{}"),
            ("200 OK", "", r#"{"items": null}"#),
            ("200 OK", "", r#"{"items": "zoe"}"#),
            ("200 OK", "", "{}"),
            ("200 OK", "", "{}"),
            ("200 OK", "", "{}"),
        ])
        .await;
        for _ in 0..3 {
            api.notification_items().await.unwrap_err();
        }
        api.voters("5", "6", 1, None, 10).await.unwrap_err();
        api.pins("5", None).await.unwrap_err();
        api.saved_messages().await.unwrap_err();
        let mut noted: Vec<String> = crate::changes::list()
            .iter()
            .map(|change| change.what.detail())
            .collect();
        noted.sort();
        assert_eq!(
            noted,
            [
                "/channels/:x/messages/pins: items, list -> missing",
                "/channels/:x/polls/:x/answers/:x: users, list -> missing",
                "/users/@me/notification-center/items: items, list -> missing",
                "/users/@me/notification-center/items: items, list -> null",
                "/users/@me/notification-center/items: items, list -> text",
                "/users/@me/saved-messages: results, list -> missing",
            ]
        );
    }

    /// A 429 from in front of Discord has no JSON: its wait, in the header
    /// alone, read as a second, and BACKCORD asked again too soon.
    #[tokio::test]
    async fn a_429_without_json_waits_as_its_header_says() {
        let (api, asked) =
            answers(&[("429 Too Many Requests", "retry-after: 30\r\n", "slow down")]).await;
        // One with a captcha's solution isn't sent again by itself.
        let captcha = crate::captcha::Captcha::from_body(&serde_json::json!({
            "captcha_key": ["captcha-required"],
            "captcha_service": "hcaptcha",
            "captcha_sitekey": "site",
        }))
        .unwrap();
        let context = serde_json::json!({});
        let error = api
            .accept_invite("code", "session", &context, Some((&captcha, "solution")))
            .await
            .unwrap_err();
        assert_eq!(
            super::slow_down(&error),
            Some(std::time::Duration::from_secs(30))
        );
        assert_eq!(asked.await.unwrap(), ["POST /invites/code"]);
    }

    /// A search Discord isn't ready for, or limits, never reads as one that
    /// found nothing: each says so, and how long Discord asks to wait.
    #[tokio::test]
    async fn a_search_not_ready_or_limited_isnt_an_empty_one() {
        let (api, _asked) = answers(&[
            (
                "202 Accepted",
                "retry-after: 90\r\n",
                r#"{"message": "Index not yet available. Try again later", "code": 110000, "documents_indexed": 0, "retry_after": 90}"#,
            ),
            (
                "429 Too Many Requests",
                "",
                r#"{"message": "You are being rate limited.", "retry_after": 300, "global": false}"#,
            ),
        ])
        .await;
        let words = [("content", "trip".to_owned())];
        let sort = crate::search::Sort::Newest;
        let answer = api.search(None, "5", &words, sort, 0, 0).await.unwrap();
        assert!(matches!(answer, super::Searched::Indexing(Some(90))));
        let error = api.search(None, "5", &words, sort, 0, 1).await.unwrap_err();
        let wait = super::slow_down(&error).expect("it says how long");
        assert!(wait > std::time::Duration::from_secs(290), "{wait:?}");
        assert!(error.to_string().contains("Try again in"), "{error}");
    }

    /// Only the newest page of a channel's pins showed.
    #[tokio::test]
    async fn pins_go_on_from_when_the_last_one_was_pinned() {
        let (api, asked) = answers(&[
            (
                "200 OK",
                "",
                r#"{"has_more": true, "items": [
                    {"pinned_at": "2026-01-02T00:00:00+00:00", "message": {"id": "9"}},
                    {"pinned_at": "2026-01-01T00:00:00+00:00", "message": {"id": "8"}}]}"#,
            ),
            (
                "200 OK",
                "",
                r#"{"has_more": false, "items": [
                    {"pinned_at": "2025-12-31T00:00:00+00:00", "message": {"id": "7"}}]}"#,
            ),
        ])
        .await;
        let (messages, next) = api.pins("5", None).await.unwrap();
        let ids: Vec<_> = messages.iter().map(|message| &message["id"]).collect();
        assert_eq!(ids, ["9", "8"]);
        assert_eq!(next.as_deref(), Some("2026-01-01T00:00:00+00:00"));
        let (messages, next) = api.pins("5", next.as_deref()).await.unwrap();
        assert_eq!((messages.len(), next), (1, None), "the last page");
        assert_eq!(
            asked.await.unwrap(),
            [
                "GET /channels/5/messages/pins?limit=50",
                "GET /channels/5/messages/pins?limit=50&before=2026-01-01T00%3A00%3A00%2B00%3A00",
            ]
        );
    }

    /// A long message cut in parts that failed halfway said nothing of the
    /// parts already posted, so sending it again posted them twice; and its
    /// file stayed in Discord's storage.
    #[tokio::test]
    async fn a_long_message_that_stops_halfway_says_how_much_went() {
        let (api, asked) = answers(&[
            (
                "200 OK",
                "",
                r#"{"attachments": [{"upload_url": "{base}/storage", "upload_filename": "a/b.txt"}]}"#,
            ),
            ("200 OK", "", ""),
            ("200 OK", "", r#"{"id": "1"}"#),
            (
                "403 Forbidden",
                "",
                r#"{"code": 50013, "message": "Missing Permissions"}"#,
            ),
            ("204 No Content", "", ""),
        ])
        .await;
        let text = "a".repeat(crate::outside_window_rest::MESSAGE_LIMIT + 1);
        let files = vec![("b.txt".to_owned(), b"hi".to_vec())];
        let error = api
            .outside_window_send("5", &text, files, None, false)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "only the first 1 of 2 parts were sent");
        assert_eq!(
            asked.await.unwrap(),
            [
                "POST /channels/5/attachments",
                "PUT /storage",
                "POST /channels/5/messages",
                "POST /channels/5/messages",
                "DELETE /attachments/a/b.txt",
            ]
        );
    }
}
