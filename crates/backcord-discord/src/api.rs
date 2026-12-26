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

mod billing;

const API: &str = "https://discord.com/api/v9";
/// The web client's page, which carries its build number.
const WEB_APP: &str = "https://discord.com/app";
const UNAUTHORIZED: &str = "Discord rejected the login. Link Discord again.";

/// How long [`Api::login_refused`] waits before asking again.
#[cfg(not(test))]
const LOGIN_RECHECK: std::time::Duration = std::time::Duration::from_secs(2);
#[cfg(test)]
const LOGIN_RECHECK: std::time::Duration = std::time::Duration::from_millis(10);
/// How a message goes, besides what it says.
#[derive(Clone, Copy, Debug)]
pub struct Sending<'a> {
    /// Matches the message to its echo from the gateway.
    pub nonce: &'a str,
    /// The message it replies to, in the same channel.
    pub reply: Option<&'a str>,
    /// Whether a reply notifies the author of what it replies to.
    pub ping_reply: bool,
    /// Notifies nobody, as `@silent` does.
    pub silent: bool,
    /// Read aloud to those viewing the channel, as `/tts` sends it;
    /// Discord leaves it out without Send TTS Messages.
    pub tts: bool,
    /// Counts its files as they go.
    pub progress: Option<&'a std::sync::Arc<crate::upload_progress::Progress>>,
}

/// A poll to post, as Discord's "Create a Poll" dialog makes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewPoll {
    pub question: String,
    pub answers: Vec<NewAnswer>,
    /// How long it takes votes, in hours: up to 32 days'.
    pub hours: u32,
    pub multiselect: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewAnswer {
    pub text: String,
    /// The emoji itself, or a custom one's `name:id`, as a reaction takes it.
    pub emoji: Option<String>,
}

impl NewPoll {
    /// The poll as a message's `poll` field takes it. A custom emoji goes
    /// by its id alone, as Discord's client sends it.
    fn body(&self) -> Value {
        let answers: Vec<Value> = self
            .answers
            .iter()
            .map(|answer| {
                let mut media = json!({"text": answer.text});
                match answer.emoji.as_deref().map(|emoji| emoji.split_once(':')) {
                    Some(Some((_, id))) => media["emoji"] = json!({"id": id, "name": ""}),
                    Some(None) => media["emoji"] = json!({"name": answer.emoji}),
                    None => {}
                }
                json!({"poll_media": media})
            })
            .collect();
        json!({
            "question": {"text": self.question},
            "answers": answers,
            "allow_multiselect": self.multiselect,
            "duration": self.hours,
            "layout_type": 1,
        })
    }
}

/// The message flag of `@silent`: no push or desktop notifications.
pub(crate) const SUPPRESS_NOTIFICATIONS: u64 = 1 << 12;
/// An invite's flag that lets whoever takes it only into its voice
/// channel, for as long as they stay: Discord's `IS_GUEST_INVITE`.
const GUEST_INVITE: u64 = 1;
/// An invite's `target_type` for an Activity: an embedded application,
/// which opens in the voice channel it lands in.
const EMBEDDED_APPLICATION: u64 = 2;
const IS_VOICE_MESSAGE: u64 = 1 << 13;
/// The type of a message reference that forwards the message, rather than
/// replying to it.
const FORWARD: u64 = 1;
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

/// What a members search gave: Discord's answer, or the seconds to wait
/// while it indexes the server.
#[derive(Debug)]
pub enum MembersSearch {
    Found(Value),
    Indexing(f64),
}

/// What a search of messages gave: Discord's page, or its answer that it's
/// still indexing, with the whole seconds its `Retry-After` asks to wait.
#[derive(Debug)]
pub enum Searched {
    Page(Value),
    Indexing(Option<u64>),
}

/// How many audit log entries Audit Log fetches at a time, as Discord's
/// client does; a page this full may have older ones.
pub const AUDIT_PAGE: usize = 50;
/// How many posts' messages Discord's client asks a forum for at a time.
pub const POSTS_PER_ASK: usize = 10;

/// Which of a channel's messages a page holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span<'a> {
    /// The newest.
    Latest,
    /// Those before a snowflake.
    Before(&'a str),
    /// Those after a snowflake, which Discord's client asks for as the
    /// timeline scrolls down through older messages.
    After(&'a str),
    /// Those on both sides of a snowflake, as for a jump to a message;
    /// Discord answers even when no message has it.
    Around(&'a str),
}

#[derive(Debug, Deserialize)]
pub struct User {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    /// The avatar's hash, none for the default one.
    #[serde(default)]
    pub avatar: Option<String>,
}

/// A file uploaded to Discord's storage, ready to attach to a message.
pub struct Upload {
    pub filename: String,
    pub uploaded_filename: String,
    /// Its description, the alt text Discord's client sends with a file.
    pub description: Option<String>,
    /// A voice message's recording, which its attachment describes.
    pub voice: Option<VoiceClip>,
}

/// A voice message's recording, as its attachment says to Discord: how
/// long it plays, in seconds, and its loudness, base64 of up to 256 bytes,
/// each from 0 to 255, as Discord's apps send it.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceClip {
    pub duration_secs: f32,
    pub waveform: String,
}

/// A file to send with a message: its name, its contents, and its
/// description (alt text), which Discord's client names in the message's
/// `attachments` beside the upload.
#[derive(Clone, Debug, Default)]
pub struct NewFile {
    pub name: String,
    pub data: crate::upload_progress::Contents,
    pub description: Option<String>,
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

const MIB: u64 = 1024 * 1024;

/// The largest file this account may send, in bytes: by its Nitro, as
/// [`crate::service::Account::premium_type`], or in a server boosted to
/// `premium_tier` 2 or 3, by the server's, whichever allows more. These are
/// Discord's limits since August 2026. Its client's own constant without
/// Nitro is still 10 MiB, but the client raises every limit to at least
/// 20 MiB before checking a file or naming the limit.
pub fn upload_limit(premium_type: u8, premium_tier: Option<u8>) -> u64 {
    let own = match premium_type {
        2 => 500 * MIB,
        1 | 3 => 50 * MIB,
        _ => 20 * MIB,
    };
    let boosted = match premium_tier {
        Some(3) => 100 * MIB,
        Some(2) => 50 * MIB,
        _ => 0,
    };
    own.max(boosted)
}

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

/// Discord's codes for an account its owner disabled, or scheduled for
/// deletion.
const ACCOUNT_SCHEDULED_FOR_DELETION: u64 = 20011;
const ACCOUNT_DISABLED: u64 = 20013;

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

/// Discord answered a download with this error status.
#[derive(Debug)]
pub struct Refused(pub StatusCode);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Discord answered {}", self.0)
    }
}

impl std::error::Error for Refused {}

/// Discord asked BACKCORD to wait this long before asking again: a 429, or
/// a limit BACKCORD knew would hold the request longer than
/// [`crate::limits::MAX_WAIT`]. [`slow_down`] finds it in an error's chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlowDown(pub std::time::Duration);

/// Discord doesn't know the login and password a sign-in went with
/// (`INVALID_LOGIN`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLogin;

impl std::fmt::Display for InvalidLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Login or password is invalid.")
    }
}

impl std::error::Error for InvalidLogin {}

impl std::fmt::Display for SlowDown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Discord asks BACKCORD to slow down. Try again in {} s.",
            self.0.as_secs_f64().ceil()
        )
    }
}

impl std::error::Error for SlowDown {}

/// How long Discord asked to wait before a failed request may go again,
/// if it asked.
pub fn slow_down(error: &anyhow::Error) -> Option<std::time::Duration> {
    error.downcast_ref::<SlowDown>().map(|slow| slow.0)
}

impl Refused {
    /// Whether the host asked to be asked less.
    pub fn rate_limited(&self) -> bool {
        self.0 == StatusCode::TOO_MANY_REQUESTS
    }

    /// Whether the file isn't there any more.
    pub fn gone(&self) -> bool {
        matches!(self.0, StatusCode::NOT_FOUND | StatusCode::GONE)
    }
}

/// Part of a file from [`Api::download_part`], its bytes as they arrive.
pub struct FilePart<S> {
    /// Where its bytes start in the file: 0 when the server sent the whole
    /// file in place of the part asked for.
    pub start: u64,
    /// The whole file's size, when the server says.
    pub size: Option<u64>,
    pub chunks: S,
}

/// A `Content-Range` header's first byte and the file's whole size, when it
/// gives one: `bytes 100-199/1000` or `bytes 100-199/*`.
fn content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let (range, size) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    let size = match size.trim() {
        "*" => None,
        size => Some(size.parse().ok()?),
    };
    Some((start, size))
}

/// A download larger than it was allowed to be.
#[derive(Debug)]
pub struct TooLarge;

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the file is too large")
    }
}

impl std::error::Error for TooLarge {}

/// A download that Discord stopped answering for [`STALL`], given up so it
/// doesn't hold its turn.
#[derive(Debug)]
pub struct Stalled;

impl std::fmt::Display for Stalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Discord stopped sending the file")
    }
}

impl std::error::Error for Stalled {}

/// A request to read that Discord took and never answered, given up after
/// [`SILENCE`], or any whose answer stopped halfway for [`STALL`].
#[derive(Debug)]
struct Silent;

impl std::fmt::Display for Silent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Discord didn't answer")
    }
}

impl std::error::Error for Silent {}

/// How many times in a row a download into a file that broke off goes on
/// from where it was, after 1, 2, 4 and 8 seconds. It started over from
/// nothing, only once the person asked again, however little was missing.
const CONTINUES: u32 = 4;
#[cfg(not(test))]
const CONTINUE_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
#[cfg(test)]
const CONTINUE_WAIT: std::time::Duration = std::time::Duration::from_millis(10);
/// How much must come between two breaks for the count to start over.
const FURTHER: u64 = 1024 * 1024;

/// What tells a file apart from a later one at its address, for `If-Range`:
/// its strong `ETag`, or else when it was last changed.
fn version(headers: &header::HeaderMap) -> Option<header::HeaderValue> {
    headers
        .get(header::ETAG)
        .filter(|tag| tag.as_bytes().starts_with(b"\""))
        .or_else(|| headers.get(header::LAST_MODIFIED))
        .cloned()
}

/// Whether a request's connection broke before any answer came. One never
/// connected isn't: that has its own tries.
fn broke(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<reqwest::Error>()
        .is_some_and(|error| error.is_request() && !error.is_connect() && !error.is_timeout())
}

/// How long a download may wait for Discord's next bytes. A connection lost
/// to a network change or sleep sends nothing more, and without a limit its
/// downloads would hold their turns, and every download after them would
/// wait, until BACKCORD closed.
const STALL: std::time::Duration = std::time::Duration::from_secs(20);

/// How long a GET may wait for its answer to begin. The connection's pings
/// tell a dead one, not a server that takes the request and says nothing:
/// a channel's messages then loaded until BACKCORD closed. An answer that
/// began may take as long as it needs, while its bytes come.
const SILENCE: std::time::Duration = std::time::Duration::from_secs(30);

/// Discord's own code and words for a refusal, in its error's chain: `{:#}`
/// shows them, and [`code`] finds the code.
#[derive(Debug)]
pub struct DiscordError {
    pub code: u64,
    pub message: String,
}

impl std::fmt::Display for DiscordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "code {}: {}", self.code, self.message)
    }
}

impl std::error::Error for DiscordError {}

/// The code Discord refused a request with, if it gave one.
pub fn code(error: &anyhow::Error) -> Option<u64> {
    error
        .downcast_ref::<DiscordError>()
        .map(|refusal| refusal.code)
}

/// Where a request that got no answer may have ended up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// Nothing went to Discord: no connection could be made.
    Unreached,
    /// The connection broke, or no answer came in time: Discord may have
    /// taken it.
    Unsure,
    /// It broke, or the storage failed, while a message's files went, before
    /// the message did: Discord has no message.
    Upload,
}

/// Why a message's files didn't go, in the error's chain: the message itself
/// was never posted. It says what the failure under it says.
#[derive(Debug)]
struct Unposted(String);

impl std::fmt::Display for Unposted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unposted {}

/// Marks a failure of a message's files, for [`lost`].
pub(crate) fn unposted(error: anyhow::Error) -> anyhow::Error {
    let said = error.to_string();
    error.context(Unposted(said))
}

/// Whether a request failed for want of a connection rather than by
/// Discord's answer, and whether Discord may have got it all the same.
pub fn lost(error: &anyhow::Error) -> Option<Lost> {
    let upload = error.is::<Unposted>();
    // A storage, or Discord before it, that failed rather than refused may
    // take them the next time: a message with files failed at once.
    let failed = || {
        error
            .downcast_ref::<Refused>()
            .is_some_and(|Refused(status)| {
                status.is_server_error() || *status == StatusCode::REQUEST_TIMEOUT
            })
    };
    if upload && (error.is::<Stalled>() || error.is::<Silent>() || failed()) {
        return Some(Lost::Upload);
    }
    if error.is::<Silent>() {
        return Some(Lost::Unsure);
    }
    let error = error.downcast_ref::<reqwest::Error>()?;
    if error.is_connect() {
        Some(Lost::Unreached)
    } else if error.is_request() || error.is_timeout() || error.is_body() || error.is_decode() {
        // An answer cut short counts too: Discord took the request.
        Some(if upload { Lost::Upload } else { Lost::Unsure })
    } else {
        None
    }
}

/// Whether a download failed before Discord answered it: the network, or
/// all of Discord, is out of reach, which says nothing about the file.
pub fn unanswered(error: &anyhow::Error) -> bool {
    error.downcast_ref::<reqwest::Error>().is_some_and(|error| {
        error.status().is_none() && (error.is_connect() || error.is_request() || error.is_timeout())
    })
}

/// Whether a failed [`Api::download`] may work if tried later: Discord was
/// out of reach, failed or asked BACKCORD to slow down, rather than refusing the
/// file or BACKCORD refusing what came.
pub fn may_work_later(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<Refused>() {
        Some(Refused(status)) => {
            status.is_server_error()
                || matches!(
                    *status,
                    StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
                )
        }
        None => {
            error.downcast_ref::<reqwest::Error>().is_some()
                || error.downcast_ref::<Stalled>().is_some()
                || error.downcast_ref::<Silent>().is_some()
        }
    }
}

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

    /// Reads the web client's current build number from its page, as a
    /// browser loads that page before the client connects, and keeps it on
    /// disk for the next start. Once a run is enough; until then, and if the
    /// page can't be read, BACKCORD sends the last one it knew.
    pub async fn learn_build_number(&self) {
        /// The page sets it near the top; the whole page is about 75 KiB.
        const READ: usize = 256 << 10;
        // Bot Accounts: a bot says no client's build.
        if client::test_server().is_some() || crate::botlogin::is_bot(&self.token()) {
            return;
        }
        if client::knows_build_number() {
            self.learn_desktop_version().await;
            return;
        }
        let read = async {
            let mut response = self
                .http
                .now()
                .get(WEB_APP)
                .header(header::ACCEPT, "text/html")
                .send()
                .await?
                .error_for_status()?;
            let mut page = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                page.extend_from_slice(&chunk);
                if client::learn_build_number(&page) || page.len() >= READ {
                    break;
                }
            }
            anyhow::Ok(())
        };
        let page = async {
            match tokio::time::timeout(std::time::Duration::from_secs(10), read).await {
                Ok(Ok(())) if client::knows_build_number() => {
                    let number = client::known_build_number();
                    let _ = tokio::task::spawn_blocking(move || {
                        crate::cache::keep_build_number(number);
                    })
                    .await;
                }
                Ok(Ok(())) => tracing::warn!("Discord's web page gave no build number"),
                Ok(Err(error)) => tracing::warn!(%error, "could not read Discord's web page"),
                Err(_) => tracing::warn!("Discord's web page didn't load"),
            }
        };
        // Together: a first start, and a sign-in's code, wait for both.
        tokio::join!(page, self.learn_desktop_version());
    }

    /// Reads the desktop app's current version from Discord's update
    /// server, as the app itself asks it, and keeps it on disk for the
    /// next start. Once a run is enough; until then BACKCORD says the last
    /// one it knew.
    async fn learn_desktop_version(&self) {
        if client::test_server().is_some() || client::knows_desktop_version() {
            return;
        }
        // The app updates through the distributions' manifest on Windows and
        // Linux alike, asked as its updater asks it, with this install's id:
        // only then does the manifest carry `metadata_version`, the native
        // build the app's properties say. The old endpoint still answers for
        // Windows, with a version from 2021.
        let install = tokio::task::spawn_blocking(crate::cache::install_id)
            .await
            .unwrap_or_else(|_| client::random_uuid());
        let platform = if cfg!(windows) { "win" } else { "linux" };
        let url = format!(
            "https://updates.discord.com/distributions/app/manifests/latest?install_id={install}&channel=stable&platform={platform}&arch=x64"
        );
        let read = async {
            let answer: Value = self
                .http
                .now()
                .get(url)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await
                .map(|body| serde_json::from_slice(&body).unwrap_or(Value::Null))?;
            anyhow::Ok((manifest_version(&answer), manifest_native_build(&answer)))
        };
        match tokio::time::timeout(std::time::Duration::from_secs(10), read).await {
            Ok(Ok((Some(version), native))) if client::learn_desktop_version(&version) => {
                let native = native.filter(|&native| client::learn_native_build_number(native));
                tracing::info!(%version, native, "Discord's desktop app, as its update server names it");
                let _ = tokio::task::spawn_blocking(move || {
                    crate::cache::keep_desktop_version(&version);
                    if let Some(native) = native {
                        crate::cache::keep_native_build_number(native);
                    }
                })
                .await;
            }
            Ok(Ok(_)) => tracing::warn!("Discord's update server gave no desktop version"),
            Ok(Err(error)) => tracing::warn!(%error, "could not read Discord's update server"),
            Err(_) => tracing::warn!("Discord's update server didn't answer"),
        }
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
            match self.http.now().execute(request).await {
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
    async fn fingerprint(&self) -> Option<String> {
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
    async fn sign_in(&self, method: Method, path: &str) -> RequestBuilder {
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

    /// Starts a stage on a stage channel with a topic, as its moderator,
    /// seen by the server's members alone (privacy level 2), and with
    /// `notify` telling @everyone it started (`send_start_notification`,
    /// which Mention @everyone allows).
    pub async fn create_stage_instance(
        &self,
        channel: &str,
        topic: &str,
        notify: bool,
    ) -> Result<Value> {
        let body = json!({
            "channel_id": channel,
            "topic": topic,
            "privacy_level": 2,
            "send_start_notification": notify,
        });
        self.json(with_json(
            self.request(Method::POST, "/stage-instances"),
            &body,
        ))
        .await
    }

    /// Changes a live stage's topic.
    pub async fn edit_stage_instance(&self, channel: &str, topic: &str) -> Result<Value> {
        let path = format!("/stage-instances/{}", encode(channel));
        self.json(with_json(
            self.request(Method::PATCH, &path),
            &json!({"topic": topic}),
        ))
        .await
    }

    /// Ends a live stage.
    pub async fn delete_stage_instance(&self, channel: &str) -> Result<()> {
        let path = format!("/stage-instances/{}", encode(channel));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Joins HypeSquad Online in a house (1 Bravery, 2 Brilliance, 3
    /// Balance), or leaves it for none. USER_UPDATE follows with the
    /// account's new flags.
    pub async fn set_hypesquad(&self, house: Option<u8>) -> Result<()> {
        match house {
            Some(house) => {
                self.empty(with_json(
                    self.request(Method::POST, "/hypesquad/online"),
                    &json!({"house_id": house}),
                ))
                .await
            }
            None => {
                self.empty(self.request(Method::DELETE, "/hypesquad/online"))
                    .await
            }
        }
    }

    /// A request of Developer Portal (`developer_tools`): `method` on `path`, with
    /// `body` for a POST or PATCH; its JSON, or `null` for none.
    /// `Discord::developer_tools_dev` checks the method and path.
    pub(crate) async fn developer_tools_dev(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        let method = Method::from_bytes(method.as_bytes()).context("not a method")?;
        let wants_body = method == Method::POST || method == Method::PATCH;
        let request = self.request(method, path);
        let request = match body {
            Some(body) => with_json(request, body),
            None if wants_body => with_json(request, &json!({})),
            None => request,
        };
        self.json_or_null(request).await
    }

    /// A read for the "channel_extras" plug-ins (Summaries, Server Hub): `path`'s
    /// JSON, as asked with GET. `Discord::channel_extras_read` checks the path.
    pub(crate) async fn channel_extras_read(&self, path: &str) -> Result<Value> {
        self.json(self.request(Method::GET, path)).await
    }

    /// Changes this account's voice state on a stage of `guild`: whether
    /// it's in the audience, and when it asked to speak.
    pub async fn modify_own_voice_state(&self, guild: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{}/voice-states/@me", encode(guild));
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Moves someone on a stage of `guild` to its speakers, inviting them,
    /// or to its audience, as a moderator.
    pub async fn modify_voice_state(&self, guild: &str, user: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{}/voice-states/{}", encode(guild), encode(user));
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// The devices signed in to this account, as Discord's Devices settings
    /// list them.
    pub async fn auth_sessions(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/auth/sessions")).await
    }

    /// Signs devices out of this account by their sessions' hashes, as
    /// Discord's Devices settings do; Discord may hold it back for
    /// two-factor authentication.
    pub async fn logout_sessions(&self, hashes: &[String]) -> Result<()> {
        let body = json!({"session_id_hashes": hashes});
        self.empty(with_json(
            self.request(Method::POST, "/auth/sessions/logout"),
            &body,
        ))
        .await
    }

    /// Whether another account has the username `username`, as Discord's
    /// client asks while a new one is written.
    pub async fn username_taken(&self, username: &str) -> Result<bool> {
        let body = json!({"username": username});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/pomelo-attempt"),
                &body,
            ))
            .await?;
        Ok(answer["taken"].as_bool().unwrap_or(false))
    }

    /// Changes the account itself (`PATCH /users/@me`): its username, email
    /// or password, each with the current password. Discord answers with
    /// the user and, for a new password, the login that takes the old
    /// one's place.
    pub async fn modify_account(&self, body: &Value) -> Result<Value> {
        self.json(with_json(self.request(Method::PATCH, "/users/@me"), body))
            .await
    }

    /// Has Discord email a code to the account's verified address, the
    /// first step of changing it.
    pub async fn email_change_challenge(&self) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PUT, "/users/@me/email"),
            &json!({}),
        ))
        .await
    }

    /// Trades the code Discord emailed for the token that changes the
    /// address.
    pub async fn verify_email_code(&self, code: &str) -> Result<String> {
        let body = json!({"code": code});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/email/verify-code"),
                &body,
            ))
            .await?;
        answer["token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord gave no token for the code")
    }

    /// Turns two-factor authentication on with an authenticator app: with
    /// the password alone Discord checks it, refusing with
    /// [`crate::security::PASSWORD_CHECKED`] when it's right; with the
    /// secret and a code from the app it turns it on, answering with a new
    /// login and the backup codes.
    pub async fn enable_totp(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/totp/enable"),
            body,
        ))
        .await
    }

    /// Turns two-factor authentication off, which Discord confirms with it
    /// first; Discord answers with a new login.
    pub async fn disable_totp(&self) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/totp/disable"),
            &json!({}),
        ))
        .await
    }

    /// Has Discord email a key that shows the backup codes, once the
    /// password is right; the nonce that shows them comes back.
    pub async fn backup_codes_challenge(&self, password: &str) -> Result<String> {
        let body = json!({"password": password});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/auth/verify/view-backup-codes-challenge"),
                &body,
            ))
            .await?;
        answer["nonce"]
            .as_str()
            .map(str::to_owned)
            .context("Discord didn't start showing the backup codes")
    }

    /// The backup codes, with the key Discord emailed and the nonce of
    /// [`Self::backup_codes_challenge`].
    pub async fn backup_codes(&self, key: &str, nonce: &str) -> Result<Value> {
        let body = json!({"key": key, "nonce": nonce, "regenerate": false});
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/codes-verification"),
            &body,
        ))
        .await
    }

    /// The servers this account is in, as partial servers with their
    /// features.
    pub async fn own_guilds(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/guilds"))
            .await
    }

    /// The account as Discord's account settings read it: with its email,
    /// phone, age group and two-factor methods.
    pub async fn current_user(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me")).await
    }

    /// The account's security keys and passkeys.
    pub async fn webauthn_credentials(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/mfa/webauthn/credentials"))
            .await
    }

    /// Starts adding a passkey or security key, as Register a Security Key
    /// does: `POST /users/@me/mfa/webauthn/credentials` with no parameters
    /// gives the ticket and the creation options (a JSON string) the
    /// authenticator makes it for; see [`crate::webauthn::register`].
    pub async fn start_webauthn_credential(&self) -> Result<(String, String)> {
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/mfa/webauthn/credentials"),
                &json!({}),
            ))
            .await?;
        match (answer["ticket"].as_str(), answer["challenge"].as_str()) {
            (Some(ticket), Some(challenge)) => Ok((ticket.to_owned(), challenge.to_owned())),
            _ => Err(anyhow!("Discord didn't start adding a passkey.")),
        }
    }

    /// Adds the passkey the authenticator made for the ticket's options,
    /// named 1 to 32 characters: `{id, type, name, backup_codes}`, the
    /// backup codes when it turned two-factor authentication on.
    pub async fn finish_webauthn_credential(
        &self,
        name: &str,
        ticket: &str,
        credential: &str,
    ) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/mfa/webauthn/credentials"),
            &json!({"name": name, "ticket": ticket, "credential": credential}),
        ))
        .await
    }

    /// Renames a security key, as its Options' Rename does: 1 to 32
    /// characters.
    pub async fn rename_webauthn_credential(&self, id: &str, name: &str) -> Result<()> {
        let path = format!("/users/@me/mfa/webauthn/credentials/{}", encode(id));
        self.json(with_json(
            self.request(Method::PATCH, &path),
            &json!({ "name": name }),
        ))
        .await
        .map(drop)
    }

    /// `POST /users/@me/remote-auth`: the login another device's QR code
    /// started, by the fingerprint its link carries; the handshake token
    /// that approves or cancels it.
    pub async fn remote_auth_session(&self, fingerprint: &str) -> Result<String> {
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/remote-auth"),
                &json!({ "fingerprint": fingerprint }),
            ))
            .await?;
        answer["handshake_token"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("Discord found no login for that link."))
    }

    /// Approves the login a handshake token stands for, which signs the
    /// other device in (`/finish`, with a token that doesn't expire, as
    /// Discord's apps ask), or turns it down (`/cancel`).
    pub async fn remote_auth_answer(&self, handshake: &str, approve: bool) -> Result<()> {
        let (path, body) = if approve {
            (
                "/users/@me/remote-auth/finish",
                json!({ "handshake_token": handshake, "temporary_token": false }),
            )
        } else {
            (
                "/users/@me/remote-auth/cancel",
                json!({ "handshake_token": handshake }),
            )
        };
        self.empty(with_json(self.request(Method::POST, path), &body))
            .await
    }

    /// Removes a security key; Discord may hold it back for two-factor
    /// authentication.
    pub async fn delete_webauthn_credential(&self, id: &str) -> Result<()> {
        let path = format!("/users/@me/mfa/webauthn/credentials/{}", encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// `POST /users/@me/phone`: with `phone` Discord texts it a code; with
    /// the `phone_token` that code gave and the password it adds the number.
    pub async fn add_phone(&self, body: &Value) -> Result<()> {
        self.empty(with_json(
            self.request(Method::POST, "/users/@me/phone"),
            body,
        ))
        .await
    }

    /// Trades the code Discord texted `phone` for the token that adds it.
    pub async fn verify_phone(&self, phone: &str, code: &str) -> Result<String> {
        let body = json!({"phone": phone, "code": code});
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/phone-verifications/verify"),
                &body,
            ))
            .await?;
        answer["token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord gave no token for the code")
    }

    /// Removes the account's phone number, confirmed by the password.
    pub async fn remove_phone(&self, password: &str) -> Result<()> {
        let body = json!({"password": password, "change_phone_reason": "user_settings_update"});
        self.empty(with_json(
            self.request(Method::DELETE, "/users/@me/phone"),
            &body,
        ))
        .await
    }

    /// Turns codes texted to the phone on or off as a way to confirm
    /// two-factor authentication.
    pub async fn sms_mfa(&self, on: bool, password: &str) -> Result<()> {
        let path = if on {
            "/users/@me/mfa/sms/enable"
        } else {
            "/users/@me/mfa/sms/disable"
        };
        let body = json!({"password": password});
        self.empty(with_json(self.request(Method::POST, path), &body))
            .await
    }

    /// Disables the account, or with `delete` marks it for deletion; either
    /// ends every login.
    pub async fn remove_account(&self, delete: bool, password: &str) -> Result<()> {
        let path = if delete {
            "/users/@me/delete"
        } else {
            "/users/@me/disable"
        };
        let body = json!({"password": password});
        self.empty(with_json(self.request(Method::POST, path), &body))
            .await
    }

    /// Agrees again to Discord's Terms of Service and Privacy Policy, as
    /// the `AGREEMENTS` required action asks after they change: `PATCH
    /// /users/@me/agreements`. Discord ends the action with
    /// USER_REQUIRED_ACTION_UPDATE.
    pub async fn accept_agreements(&self) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PATCH, "/users/@me/agreements"),
            &json!({"terms": true, "privacy": true}),
        ))
        .await
    }

    /// Has Discord send the link that verifies the account's email again.
    pub async fn resend_verification(&self) -> Result<()> {
        self.empty(with_json(
            self.request(Method::POST, "/auth/verify/resend"),
            &json!({}),
        ))
        .await
    }

    /// The account's latest data request, or none (204).
    pub async fn harvest(&self) -> Result<Value> {
        self.json_or_null(self.request(Method::GET, "/users/@me/harvest"))
            .await
    }

    /// Asks for a copy of the account's data, which Discord emails once
    /// it's ready. Discord answers with the harvest.
    pub async fn request_harvest(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/harvest"),
            body,
        ))
        .await
    }

    /// The consents to use the account's data.
    pub async fn consents(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/consent"))
            .await
    }

    /// Grants or revokes one consent (`personalization`); Discord answers
    /// with the consents.
    pub async fn set_consent(&self, consent: &str, on: bool) -> Result<Value> {
        let body = if on {
            json!({"grant": [consent], "revoke": []})
        } else {
            json!({"grant": [], "revoke": [consent]})
        };
        self.json(with_json(
            self.request(Method::POST, "/users/@me/consent"),
            &body,
        ))
        .await
    }

    /// The kinds of email the account takes.
    pub async fn email_settings(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/email-settings"))
            .await
    }

    /// Turns a kind of email on or off; Discord answers with all the
    /// email settings.
    pub async fn set_email_category(&self, category: &str, on: bool) -> Result<Value> {
        let body = json!({"settings": {"categories": {category: on}}});
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/email-settings"),
            &body,
        ))
        .await
    }

    /// The report menu of a kind (`message` or `user`): Discord's tree of
    /// questions for a report.
    pub async fn report_menu(&self, kind: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/reporting/menu/{kind}")))
            .await
    }

    /// Posts a finished report to `path`, the menu's postback (see
    /// [`crate::reporting::postback_path`]); Discord answers with the report's
    /// id.
    pub async fn submit_report(&self, path: &str, body: &Value) -> Result<Value> {
        self.json_or_null(with_json(self.request(Method::POST, path), body))
            .await
    }

    /// Family Center: the account's links and the week's activity.
    pub(crate) async fn family_center(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/family-center/@me"))
            .await
    }

    /// The code a parent links this teen's account with.
    pub(crate) async fn family_link_code(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/family-center/@me/link-code"))
            .await
    }

    /// Changes a Family Center link, or asks for one.
    pub(crate) async fn change_family_link(
        &self,
        change: &crate::family_center::Change,
    ) -> Result<()> {
        let (method, body) = change.asks();
        self.empty(with_json(
            self.request(method, "/users/@me/linked-users"),
            &body,
        ))
        .await
    }

    /// The account's standing and violations.
    pub async fn safety_hub(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/safety-hub/@me"))
            .await
    }

    /// Gives Discord the public half of this sign-in's verification key, so
    /// others' clients can tell it's this account's.
    pub(crate) async fn upload_voice_key(&self, body: &Value) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PUT, "/voice/public-keys"),
            body,
        ))
        .await
    }

    /// Asks Discord to review a violation, saying why (its appeal signal)
    /// and, if written, a note.
    pub async fn request_review(&self, violation: &str, signal: u8, note: &str) -> Result<()> {
        let path = format!("/safety-hub/request-review/{}", encode(violation));
        let body = json!({"signal": signal, "user_input": note});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Starts confirming the account's age with Discord's partner; the page
    /// that does it comes back.
    pub async fn verify_age(&self) -> Result<String> {
        let answer = self
            .json(with_json(
                self.request(Method::POST, "/age-verification/verify"),
                &json!({}),
            ))
            .await?;
        answer["verification_webview_url"]
            .as_str()
            .map(str::to_owned)
            .context("Discord gave no page to confirm the age on")
    }

    /// Bot Accounts: up to 1000 of a server's members after the user
    /// `after`, by id, as `GET /guilds/{id}/members` lists them to a bot
    /// with the Server Members intent.
    pub(crate) async fn bot_members(&self, guild: &str, after: Option<&str>) -> Result<Value> {
        let path = format!(
            "/guilds/{guild}/members?limit=1000&after={}",
            after.unwrap_or("0")
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Bot Accounts: the bot's own application, whose `flags` say which
    /// privileged intents it has.
    pub(crate) async fn bot_application(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/applications/@me"))
            .await
    }

    /// The account the token belongs to.
    pub async fn me(&self) -> Result<User> {
        let body = self.json(self.request(Method::GET, "/users/@me")).await?;
        serde_json::from_value(body).context("could not understand Discord's answer")
    }

    /// Streams the games Discord detects to `file`, so no whole copy of the
    /// list sits in memory. As Discord's desktop client does, it asks the
    /// CDN, which answers without the list when `etag` is still its version.
    pub(crate) async fn detectable_games(
        &self,
        file: std::fs::File,
        etag: Option<&str>,
    ) -> Result<GameList> {
        use tokio::io::AsyncWriteExt;
        const LIMIT: u64 = 32 * 1024 * 1024;
        let mut request = self
            .http
            .now()
            .get(format!("{}/detectables/games-v1.json", crate::ready::cdn()));
        if let Some(etag) = etag {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let mut response = request.send().await.context("Can't reach Discord.")?;
        if response.status() == StatusCode::NOT_MODIFIED {
            return Ok(GameList::Unchanged);
        }
        if !response.status().is_success() {
            return Err(Refused(response.status()).into());
        }
        let etag = response
            .headers()
            .get(header::ETAG)
            .and_then(|etag| etag.to_str().ok())
            .map(str::to_owned);
        let mut file = tokio::fs::File::from_std(file);
        let mut size = 0;
        while let Some(chunk) = response.chunk().await? {
            size += chunk.len() as u64;
            if size > LIMIT {
                bail!("game catalogue exceeds 32 MiB");
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(GameList::Written(etag))
    }

    /// The application a game's Rich Presence names, for its name, as the
    /// desktop client asks when a game connects.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) async fn rpc_application(&self, id: &str) -> Result<Value> {
        let path = format!("/oauth2/applications/{id}/rpc");
        self.json(self.request(Method::GET, &path)).await
    }

    /// What an application's OAuth2 access token may do, and whose it is,
    /// as an RPC client's AUTHENTICATE asks: `GET /oauth2/@me` with the
    /// token instead of the account's.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) async fn oauth_me(&self, access_token: &str) -> Result<Value> {
        // Sent on its own: a 401 here refuses the application's token,
        // never the account's login, which `execute` would stop on.
        let response = self
            .unsigned(Method::GET, "/oauth2/@me")
            .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
            .send()
            .await?;
        let status = response.status();
        let body = response.bytes().await?;
        anyhow::ensure!(status.is_success(), "Discord refused the token: {status}");
        serde_json::from_slice(&body).context("could not understand Discord's answer")
    }

    /// A Rich Presence invite in a DM, as Discord's client sends one: an
    /// `activity` of `kind` 1 (JOIN), inviting to the game this session
    /// plays, 3 (LISTEN), inviting to listen along on Spotify, which names
    /// no application, or 5 (JOIN_REQUEST), asking to be invited to the party
    /// the other plays in; it names this gateway session and the party.
    pub(crate) async fn send_activity_invite(
        &self,
        channel: &str,
        kind: u8,
        application: Option<&str>,
        session: &str,
        party: Option<&str>,
    ) -> Result<()> {
        let path = format!("/channels/{}/messages", encode(channel));
        let mut body = json!({
            "content": "",
            "tts": false,
            "activity": {"type": kind, "session_id": session, "party_id": party},
        });
        if let Some(application) = application {
            body["application_id"] = json!(application);
        }
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// The App Directory's categories, as the client lists them; see
    /// [`crate::app_directory`].
    pub async fn directory_categories(&self) -> Result<Value> {
        self.json(self.request(
            Method::GET,
            "/application-directory-static/categories?locale=en-US",
        ))
        .await
    }

    /// A SKU's published listing in its app's store.
    pub async fn published_listing(&self, sku: &str) -> Result<Value> {
        let path = format!("/store/published-listings/skus/{}", encode(sku));
        self.json(self.request(Method::GET, &path)).await
    }

    /// One of a server's Server Insights lists
    /// (`/guilds/{id}/analytics/{path}`), `query` its days and interval;
    /// see [`crate::insights`].
    pub async fn guild_analytics(&self, guild: &str, path: &str, query: &str) -> Result<Value> {
        let path = format!("/guilds/{}/analytics/{path}?{query}", encode(guild));
        self.json(self.request(Method::GET, &path)).await
    }

    /// A page of the App Directory's search, by words, in a category or
    /// all: `{results: [{type, data}], num_pages, ...}`.
    pub async fn directory_search(
        &self,
        query: &str,
        category: Option<u64>,
        page: u32,
    ) -> Result<Value> {
        let path = {
            let mut query_string = url::form_urlencoded::Serializer::new(String::new());
            query_string
                .append_pair("query", query)
                .append_pair("page", &page.max(1).to_string())
                .append_pair("page_size", &crate::app_directory::PAGE_SIZE.to_string())
                .append_pair("locale", "en-US");
            if let Some(category) = category {
                query_string.append_pair("category_id", &category.to_string());
            }
            format!(
                "/application-directory-static/search?{}",
                query_string.finish()
            )
        };
        self.json(self.request(Method::GET, &path)).await
    }

    /// An app's entry in the App Directory, with its install settings.
    pub async fn directory_application(&self, application: &str) -> Result<Value> {
        let path = format!(
            "/application-directory-static/applications/{}?locale=en-US",
            encode(application)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// The Activities Discord offers (its shelf), for a server or none:
    /// `{activities: [{application_id, ...}], applications: [{id, name, icon,
    /// description}], ...}`.
    pub async fn activity_shelf(&self, guild: Option<&str>) -> Result<Value> {
        let path = match guild {
            Some(guild) => format!("/activities/shelf?guild_id={}", encode(guild)),
            None => "/activities/shelf".to_owned(),
        };
        self.json(self.request(Method::GET, &path)).await
    }

    /// Starts an application's Activity in a voice channel, or joins the one
    /// going on there, for this account's gateway session: Discord answers
    /// with nothing and tells of the instance on the gateway.
    pub async fn launch_activity(
        &self,
        channel: &str,
        application: &str,
        session: &str,
    ) -> Result<()> {
        let path = format!("/activities/{}/{}", encode(channel), encode(application));
        self.empty(with_json(
            self.request(Method::POST, &path),
            &json!({"session_id": session}),
        ))
        .await
    }

    /// Leaves an Activity's instance at `location` (`gc-...` or `pc-...`).
    pub async fn leave_activity(
        &self,
        application: &str,
        location: &str,
        instance: &str,
        session: &str,
    ) -> Result<()> {
        let path = format!(
            "/applications/{}/activities/{}/instances/{}/leave",
            encode(application),
            encode(location),
            encode(instance)
        );
        self.json_or_null(with_json(
            self.request(Method::POST, &path),
            &json!({"session_id": session}),
        ))
        .await
        .map(drop)
    }

    /// Authorizes an Activity's application for `scopes`, as its consent
    /// does: the address Discord sends back carries the code.
    pub async fn authorize_activity(
        &self,
        application: &str,
        scopes: &str,
        state: Option<&str>,
        challenge: Option<(&str, &str)>,
        context: &Value,
        install: &Value,
    ) -> Result<Value> {
        let mut path = format!(
            "/oauth2/authorize?client_id={}&response_type=code&scope={}",
            encode(application),
            encode(scopes)
        );
        if let Some(state) = state {
            path.push_str("&state=");
            path.push_str(&encode(state));
        }
        if let Some((challenge, method)) = challenge {
            path.push_str("&code_challenge=");
            path.push_str(&encode(challenge));
            path.push_str("&code_challenge_method=");
            path.push_str(&encode(method));
        }
        self.json(with_json(self.request(Method::POST, &path), &{
            let mut body = json!({"authorize": true, "location_context": context});
            // How it's installed (for the account, or in a server), as
            // `applications.commands` wants one or the other.
            if let (Some(body), Some(install)) = (body.as_object_mut(), install.as_object()) {
                body.extend(install.clone());
            }
            body
        }))
        .await
    }

    /// What an Activity's OAuth2 access token is for: `{application,
    /// scopes, expires, user}`, asked with that token, not the account's.
    ///
    /// Sent straight, past the account's refusals: Discord refusing an
    /// Activity's token says nothing of the account's login, so it mustn't
    /// stop the account's requests.
    pub async fn activity_token_owner(&self, access_token: &str) -> Result<Value> {
        let response = self
            .unsigned(Method::GET, "/oauth2/@me")
            .header(header::AUTHORIZATION, format!("Bearer {access_token}"))
            .send()
            .await
            .context("Can't reach Discord.")?;
        let status = response.status();
        let body: Value = response
            .bytes()
            .await
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        if !status.is_success() {
            bail!(
                "Discord didn't take the Activity's token ({status}): {}",
                body["message"].as_str().unwrap_or_default()
            );
        }
        Ok(body)
    }

    /// Discord's media proxy's names for images a game's Rich Presence gives
    /// by address, as the desktop client asks for them.
    pub(crate) async fn rpc_external_assets(&self, id: &str, urls: &[&str]) -> Result<Value> {
        let path = format!("/applications/{id}/external-assets");
        self.json(with_json(
            self.request(Method::POST, &path),
            &json!({"urls": urls}),
        ))
        .await
    }

    /// The links behind someone's Rich Presence buttons, which presences
    /// don't carry: asked as one is pressed, as Discord's client does.
    pub(crate) async fn activity_button(
        &self,
        user: &str,
        session: &str,
        application: &str,
        at: usize,
    ) -> Result<Option<String>> {
        let path = format!(
            "/users/{}/sessions/{}/activities/{}/metadata",
            encode(user),
            encode(session),
            encode(application)
        );
        let answer = self.json(self.request(Method::GET, &path)).await?;
        Ok(answer["button_urls"][at].as_str().map(str::to_owned))
    }

    /// The secret that joins `user`'s game, which their session `session`
    /// plays as `application`, as a Rich Presence invite they sent in
    /// `channel` as `message` lets: Get Activity Secret with the JOIN
    /// action type (1).
    pub(crate) async fn activity_secret(
        &self,
        user: &str,
        session: &str,
        application: &str,
        channel: &str,
        message: &str,
    ) -> Result<String> {
        let path = format!(
            "/users/{}/sessions/{}/activities/{}/1?channel_id={}&message_id={}",
            encode(user),
            encode(session),
            encode(application),
            encode(channel),
            encode(message)
        );
        let answer = self.json(self.request(Method::GET, &path)).await?;
        answer["secret"]
            .as_str()
            .filter(|secret| !secret.is_empty())
            .map(str::to_owned)
            .context("Discord gave no secret")
    }

    /// The images an application uploaded, by name, for its Rich Presence.
    pub(crate) async fn rpc_assets(&self, id: &str) -> Result<Value> {
        let path = format!("/oauth2/applications/{id}/assets");
        self.json(self.request(Method::GET, &path)).await
    }

    /// The latest messages that mention this account, newest first, as
    /// Discord's inbox lists them: with its roles' mentions and
    /// `@everyone` and `@here` as `roles` and `everyone` say, and only
    /// those of `guild` when one is given.
    pub async fn recent_mentions(
        &self,
        everyone: bool,
        roles: bool,
        guild: Option<&str>,
    ) -> Result<Vec<Value>> {
        let mut path = format!("/users/@me/mentions?limit=25&roles={roles}&everyone={everyone}");
        if let Some(guild) = guild {
            let _ = write!(path, "&guild_id={}", encode(guild));
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// Takes a message off this account's recent mentions, as the inbox's
    /// Mentions does when it's marked read.
    pub async fn delete_recent_mention(&self, message: &str) -> Result<()> {
        let path = format!("/users/@me/mentions/{}", encode(message));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The newest items of Discord's notification center, its inbox's For
    /// You: friend requests and suggestions, streams, events, reactions
    /// and the like. Mentions are left to [`Self::recent_mentions`].
    pub async fn notification_items(&self) -> Result<Vec<Value>> {
        let path = "/users/@me/notification-center/items?limit=50&with_mentions=false";
        let mut answer = self.json(self.request(Method::GET, path)).await?;
        match answer["items"].take() {
            Value::Array(items) => Ok(items),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// Marks an item of the notification center read, on every device.
    pub async fn read_notification_item(&self, item: &str) -> Result<()> {
        let path = format!("/users/@me/notification-center/items/{}/ack", encode(item));
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Takes an item, other than a mention, out of the notification center.
    pub async fn delete_notification_item(&self, item: &str) -> Result<()> {
        let path = format!("/users/@me/notification-center/items/{}", encode(item));
        self.empty(with_json(
            self.request(Method::DELETE, &path),
            &json!({ "item_type": "regular" }),
        ))
        .await
    }

    /// Up to [`page`] messages of a channel, newest first, as [`Span`] says.
    pub async fn messages(&self, channel: &str, span: Span<'_>) -> Result<Vec<Value>> {
        let mut path = format!("/channels/{channel}/messages?limit={}", page());
        let from = match span {
            Span::Latest => None,
            Span::Before(id) => Some(("before", id)),
            Span::After(id) => Some(("after", id)),
            Span::Around(id) => Some(("around", id)),
        };
        if let Some((side, id)) = from {
            let _ = write!(path, "&{side}={id}");
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// Up to `limit` messages of a channel, at most [`EXPORT_PAGE`],
    /// newest first: those before a snowflake, or the newest. Export Chat
    /// asks for them a page at a time.
    pub async fn messages_before(
        &self,
        channel: &str,
        before: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Value>> {
        let limit = limit.clamp(1, EXPORT_PAGE);
        let mut path = format!("/channels/{channel}/messages?limit={limit}");
        if let Some(before) = before {
            let _ = write!(path, "&before={}", encode(before));
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// A message of a channel, or none once it's gone. User accounts can't
    /// ask for one message by its id, so this asks as Discord's client does,
    /// for the one around it, which is another message when it's gone.
    pub async fn message(&self, channel: &str, id: &str) -> Result<Option<Value>> {
        let path = format!("/channels/{channel}/messages?limit=1&around={id}");
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages
                .into_iter()
                .find(|message| message["id"].as_str() == Some(id))),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// The signed-in account uses a bot's message component, submits its
    /// modal, runs an app's command or asks for an autocomplete's choices.
    /// Discord acknowledges this request before the app responds over the
    /// gateway; a successful HTTP response alone is not the app's result.
    /// Files go uploaded first, named in the body's `data.attachments`.
    ///
    /// After a 429 it goes again once, as Discord's client sends commands
    /// and forms again, only with `again`: the client drops a click or an
    /// autocomplete that was limited.
    pub async fn interact(&self, body: &Value, again: bool) -> Result<()> {
        let request = with_json(self.request(Method::POST, "/interactions"), body);
        self.send_request(request, again).await.map(drop)
    }

    /// Sends a message, as a reply when `options` names one in the same
    /// channel, with uploaded files.
    pub async fn send(
        &self,
        guild: Option<&str>,
        channel: &str,
        content: &str,
        options: Sending<'_>,
        uploads: &[Upload],
    ) -> Result<Value> {
        let mut body = message_body(content, options.nonce);
        body["tts"] = options.tts.into();
        let mut flags = 0;
        if options.silent {
            flags |= SUPPRESS_NOTIFICATIONS;
        }
        // A voice message is its recording alone, flagged.
        if uploads.iter().any(|upload| upload.voice.is_some()) {
            flags |= IS_VOICE_MESSAGE;
        }
        if flags != 0 {
            body["flags"] = flags.into();
        }
        if !uploads.is_empty() {
            body["attachments"] = attachments(uploads);
        }
        if let Some(reply) = options.reply {
            body["message_reference"] = json!({
                "guild_id": guild,
                "channel_id": channel,
                "message_id": reply,
                "type": 0,
                // The message replied to may be deleted meanwhile: the
                // reply then goes as a plain message rather than failing
                // with "Unknown message".
                "fail_if_not_exists": false,
            });
            // As Discord's client asks for a reply with its mention off:
            // everyone the text mentions, but not the author replied to.
            if !options.ping_reply {
                body["allowed_mentions"] = json!({
                    "parse": ["users", "roles", "everyone"],
                    "replied_user": false,
                });
            }
        }
        let path = format!("/channels/{channel}/messages");
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Posts a poll, a message with nothing else.
    pub async fn send_poll(&self, channel: &str, poll: &NewPoll, nonce: &str) -> Result<Value> {
        let mut body = message_body("", nonce);
        body["poll"] = poll.body();
        let path = format!("/channels/{channel}/messages");
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Posts a sticker, a message with nothing else, as Discord's client
    /// does when a sticker is clicked in its picker.
    pub async fn send_sticker(&self, channel: &str, sticker: &str, nonce: &str) -> Result<Value> {
        let mut body = message_body("", nonce);
        body["sticker_ids"] = json!([sticker]);
        let path = format!("/channels/{channel}/messages");
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Sends a message of text alone from somewhere other than the
    /// composer, saying where as Discord's client does: `context_menu` for
    /// the link Invite to Server sends, `forwarding` for the message added
    /// to a forward.
    pub async fn send_from(
        &self,
        place: &str,
        channel: &str,
        content: &str,
        nonce: &str,
        silent: bool,
    ) -> Result<Value> {
        let mut body = message_body(content, nonce);
        if silent {
            body["flags"] = SUPPRESS_NOTIFICATIONS.into();
        }
        let path = format!("/channels/{channel}/messages");
        let request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", context(place));
        self.json(request).await
    }

    /// Forwards message `id` of `channel`, in server `guild` if any, to
    /// `target`, as Discord's client does: a message with no content of its
    /// own whose reference is a forward. Discord copies the original into
    /// it.
    pub async fn forward(
        &self,
        guild: Option<&str>,
        channel: &str,
        id: &str,
        target: &str,
        nonce: &str,
        silent: bool,
    ) -> Result<Value> {
        let mut body = message_body("", nonce);
        if silent {
            body["flags"] = SUPPRESS_NOTIFICATIONS.into();
        }
        body["message_reference"] = json!({
            "guild_id": guild,
            "channel_id": channel,
            "message_id": id,
            "type": FORWARD,
        });
        let path = format!("/channels/{target}/messages");
        let request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", context("forwarding"));
        self.json(request).await
    }

    /// A user's profile, with what they share with this account, and their
    /// profile in `guild`.
    pub async fn profile(&self, user: &str, guild: Option<&str>) -> Result<Value> {
        let mut path = format!(
            "/users/{user}/profile?with_mutual_guilds=true&with_mutual_friends=true&with_mutual_friends_count=false"
        );
        if let Some(guild) = guild {
            let _ = write!(path, "&guild_id={guild}");
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// The feed behind the member list's Activity panel, from where
    /// `refresh_token` left off; see [`crate::activity_feed`].
    pub async fn activity_feed(&self, refresh_token: Option<&str>) -> Result<Value> {
        let mut path =
            "/content-inventory/users/@me?for_game_profile=false&feature=inbox".to_owned();
        if let Some(token) = refresh_token {
            let _ = write!(path, "&refresh_token={}", encode(token));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// A user's levelling badges, with their levels and how far along they
    /// are: `{"badges": [...]}`. The tooltips of a profile's badges show it.
    pub async fn badges(&self, user: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/users/{user}/badges")))
            .await
    }

    /// A shop product, such as the profile effect of a SKU, as the client
    /// fetches it to show the effect.
    /// Every category the shop has sold, each with its products, as the
    /// shop's catalog reads them: some 3 MB, which [`crate::profile::shop_frames`]
    /// reads. `/collectibles-shop` holds only the featured categories, and
    /// takes no `tab` of frames.
    pub async fn collectibles_categories(&self) -> Result<impl std::ops::Deref<Target = [u8]>> {
        let response = self
            .execute(self.request(
                Method::GET,
                "/collectibles-categories/v2?include_bundles=false",
            ))
            .await?;
        response
            .bytes()
            .await
            .context("could not read Discord's answer")
    }

    /// This account's badges, every one Discord has, as the profile editor
    /// fetches them: `{badges: [{badge_id, name, owned, hidden, ...}]}`.
    /// This account with its analytics token, which `/science` takes.
    pub(crate) async fn analytics_token(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me?with_analytics_token=true"))
            .await
    }

    /// The desktop client's telemetry, as BadgeFarmer sends it.
    pub(crate) async fn science(&self, body: &Value) -> Result<()> {
        self.empty(with_json(self.request(Method::POST, "/science"), body))
            .await
    }

    pub async fn my_badges(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/badges"))
            .await
    }

    /// A server's form for new members, if it has one.
    pub async fn member_verification(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/member-verification?with_guild=false");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Changes a server's form for new members: `enabled` and
    /// `form_fields`, whole; takes Manage Server.
    pub async fn modify_member_verification(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/member-verification");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Sends this account's filled-in form to a server.
    pub async fn join_request(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/requests/@me");
        self.json(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// A server's onboarding questions, with this account's answers.
    pub async fn onboarding(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/onboarding");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Sends this account's answers to a server's onboarding questions.
    pub async fn onboarding_responses(&self, guild: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{guild}/onboarding-responses");
        self.empty(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// This account's member object in a server.
    pub async fn own_member(&self, guild: &str) -> Result<Value> {
        let path = format!("/users/@me/guilds/{guild}/member");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Saves which of this account's badges show, and in what order.
    pub async fn badge_settings(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/badges/settings"),
            body,
        ))
        .await
    }

    /// The collectible products this account owns, as the client's shop and
    /// profile editor fetch them.
    pub async fn collectibles_purchases(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/collectibles-purchases"))
            .await
    }

    pub async fn collectibles_product(&self, sku: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/collectibles-products/{sku}")))
            .await
    }

    /// The shop's catalog as its pages read it: every category on sale,
    /// bundles and each variant of a product among its products.
    pub async fn shop_catalog(&self) -> Result<impl std::ops::Deref<Target = [u8]>> {
        let response = self
            .execute(self.request(
                Method::GET,
                "/collectibles-categories/v2?include_bundles=true&variants_return_style=1",
            ))
            .await?;
        response
            .bytes()
            .await
            .context("could not read Discord's answer")
    }

    /// This account's Orbs: `{balance}`.
    pub async fn orbs_balance(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/virtual-currency/balance"))
            .await
    }

    /// This account's saved payment methods, as Discord's checkout lists
    /// them: a card's brand and last four digits, never its number.
    pub async fn payment_sources(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/billing/payment-sources"))
            .await
    }

    /// What buying `sku` through the saved method `source` would charge,
    /// taxes and all, as Discord's checkout previews it.
    pub async fn purchase_preview(
        &self,
        sku: &str,
        source: &str,
        currency: Option<&str>,
        gift: bool,
        load_id: &str,
    ) -> Result<Value> {
        let mut path = format!(
            "/store/skus/{sku}/purchase?payment_source_id={source}&gift={gift}&load_id={}",
            encode(load_id)
        );
        if let Some(currency) = currency {
            let _ = write!(path, "&currency={}", encode(currency));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// Buys `sku` with `body` (see [`crate::shop::purchase_body`]), once,
    /// with the solution of the captcha Discord asked for before, if any.
    pub async fn purchase(
        &self,
        sku: &str,
        body: &Value,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let mut request = self.request(Method::POST, &format!("/store/skus/{sku}/purchase"));
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.purchase_once(with_json(request, body)).await
    }

    /// Claims `sku` with Orbs, once, as the checkout `checkout_id`.
    pub async fn redeem_orbs(
        &self,
        sku: &str,
        checkout_id: &str,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let mut request = self.request(
            Method::POST,
            &format!("/virtual-currency/skus/{sku}/redeem"),
        );
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.purchase_once(with_json(
            request,
            &json!({"checkout_session_id": checkout_id}),
        ))
        .await
    }

    /// Whether `recipient` may be given `sku`: `{valid}`.
    pub async fn gift_recipient(&self, recipient: &str, sku: &str) -> Result<Value> {
        self.json(self.request(
            Method::GET,
            &format!(
                "/users/@me/valid-collectibles-gift-recipient?recipient_id={recipient}&sku_id={sku}"
            ),
        ))
        .await
    }

    /// This account's last avatars, at most six: `{avatars: [{id,
    /// storage_hash, description}]}`.
    pub(crate) async fn recent_avatars(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/avatars"))
            .await
    }

    /// Takes one of the last avatars off the list, by its id.
    pub(crate) async fn delete_recent_avatar(&self, id: &str) -> Result<()> {
        let path = format!("/users/@me/avatars/{}", encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Replaces this account's board with `{widgets: [...]}`; Discord
    /// answers with the widgets it kept.
    pub(crate) async fn set_widgets(&self, body: &Value) -> Result<()> {
        self.empty(with_json(
            self.request(Method::PUT, "/users/@me/widgets"),
            body,
        ))
        .await
    }

    /// The games Discord suggests for this account's board:
    /// `{suggested_games: [id], suggested_wishlist_games: [id]}`.
    pub(crate) async fn suggested_games(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/widgets/suggested-games"))
            .await
    }

    /// The people Discord suggests as friends: `[{suggested_user, reasons,
    /// mutual_friends_count, contact_names}]`.
    pub(crate) async fn friend_suggestions(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/friend-suggestions"))
            .await
    }

    /// Takes someone off the friend suggestions.
    pub(crate) async fn dismiss_friend_suggestion(&self, user: &str) -> Result<()> {
        let path = format!("/friend-suggestions/{}", encode(user));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// What someone did lately, as the client fetches it for their profile's
    /// Activity tab: `{entries: [{content_type, extra, ...}]}`.
    pub async fn outbox(&self, user: &str) -> Result<Value> {
        let path = format!("/content-inventory/users/{user}/outbox");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Games by their ids, at most [`crate::widgets::GAMES_AT_ONCE`], as the
    /// client fetches them for a profile's widgets: `[{id, name, media: {icon,
    /// cover}, ...}]`, without those Discord doesn't know.
    pub async fn games(&self, ids: &[&str]) -> Result<Value> {
        let query: Vec<_> = ids.iter().map(|id| format!("game_ids={id}")).collect();
        let path = format!("/games?{}", query.join("&"));
        self.json(self.request(Method::GET, &path)).await
    }

    /// Game Mentions: the games whose names match `query`, as the client's
    /// game search fetches them: `[{id, name, icon}]`.
    pub async fn games_autocomplete(&self, query: &str) -> Result<Value> {
        let query: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        let path = format!("/games/autocomplete?q={query}&filter_group=default");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A wishlist, its owner's or anyone's, as the client fetches it for a
    /// profile: `{id, user_id, wishlist_items: [{sku_id, sku_name, sku, ...}]}`.
    pub async fn wishlist(&self, id: &str) -> Result<Value> {
        let path = format!("/wishlists/{id}?source=user_profile");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Applications' public objects, with their names and icons, as the
    /// client fetches them for activities: `[{id, name, icon, ...}]`.
    pub async fn public_applications(&self, ids: &[&str]) -> Result<Value> {
        let query: Vec<_> = ids
            .iter()
            .map(|id| format!("application_ids={id}"))
            .collect();
        let path = format!("/applications/public?{}", query.join("&"));
        self.json(self.request(Method::GET, &path)).await
    }

    /// The apps' commands under `resource`, `guilds/{id}`, `channels/{id}`
    /// or `users/@me`: `{applications, application_commands, version}`, or
    /// None while Discord is still building it and answers 202, as its
    /// client then asks again a while later. See [`crate::commands`].
    pub async fn command_index(&self, resource: &str) -> Result<Option<Value>> {
        let path = format!("/{resource}/application-command-index");
        let response = self.execute(self.request(Method::GET, &path)).await?;
        if response.status() == StatusCode::ACCEPTED {
            return Ok(None);
        }
        let body = response
            .bytes()
            .await
            .context("could not read Discord's answer")?;
        Ok(Some(
            serde_json::from_slice(&body).context("could not understand Discord's answer")?,
        ))
    }

    /// The message that each of up to 25 message requests is waiting with,
    /// as Discord's requests list shows it: `[{channel_id, message_preview}]`.
    pub async fn request_previews(&self, channels: &[String]) -> Result<Value> {
        let query: Vec<_> = channels
            .iter()
            .map(|channel| format!("channel_ids={channel}"))
            .collect();
        let path = format!(
            "/users/@me/message-requests/supplemental-data?{}",
            query.join("&")
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Accepts a message request, which makes it an ordinary DM.
    pub async fn accept_request(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/@me");
        // 2 is ACCEPTED.
        let body = json!({"consent_status": 2});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Ignores a message request: it leaves this account's DMs, and the
    /// sender isn't told.
    pub async fn ignore_request(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/@me");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The client to send files with now. A ping waits behind the file's own
    /// bytes, and a storage says nothing until it has them all: on a slow or
    /// lossy line the ten seconds other requests give it cut the file off,
    /// which then went again from its start.
    fn uploading(&self) -> Result<Client> {
        if let Some(uploads) = self.uploads.get() {
            return Ok(uploads.now());
        }
        let bot = crate::botlogin::is_bot(&self.token());
        let made = crate::fresh_http::FreshHttp::new(move || {
            connecting(bot)
                .http2_keep_alive_timeout(crate::upload_progress::STALL)
                .build()
                .context("could not set up HTTPS")
        })?;
        Ok(self.uploads.get_or_init(|| made).now())
    }

    /// Uploads a file to Discord's storage, as the official client does
    /// before sending a message with it.
    pub async fn upload(
        &self,
        channel: &str,
        filename: &str,
        data: impl Into<crate::upload_progress::Contents>,
        progress: Option<&std::sync::Arc<crate::upload_progress::Progress>>,
    ) -> Result<Upload> {
        let contents = data.into();
        let length = contents.length();
        let path = format!("/channels/{channel}/attachments");
        let body = json!({"files": [{
            "id": "0",
            "filename": filename,
            "file_size": length,
            "is_clip": false,
        }]});
        let answer = self
            .json(with_json(self.request(Method::POST, &path), &body))
            .await?;
        let target = &answer["attachments"][0];
        let (Some(url), Some(uploaded_filename)) = (
            target["upload_url"].as_str(),
            target["upload_filename"].as_str(),
        ) else {
            bail!("could not understand Discord's answer");
        };
        if let Some(progress) = progress {
            progress.prepared(length);
        }
        let body = crate::upload_progress::Counted::new(contents, progress.cloned());
        let stalled = crate::upload_progress::stalled(
            body.given(),
            length,
            crate::upload_progress::STALL,
            crate::upload_progress::ANSWER,
        );
        // The upload URL is signed, so it takes no login.
        let sending = self
            .uploading()?
            .put(url)
            .header(header::CONTENT_LENGTH, length)
            .body(reqwest::Body::wrap(body))
            .send();
        // However long a file takes, as long as its bytes go.
        let response = tokio::select! {
            response = sending => response.context("Can't reach Discord's file storage.")?,
            () = stalled => {
                return Err(anyhow::Error::new(Stalled)
                    .context("Can't reach Discord's file storage."));
            }
        };
        if !response.status().is_success() {
            let status = response.status();
            return Err(anyhow::Error::new(Refused(status))
                .context(format!("Discord's file storage answered {status}.")));
        }
        Ok(Upload {
            filename: filename.to_owned(),
            uploaded_filename: uploaded_filename.to_owned(),
            description: None,
            voice: None,
        })
    }

    /// Removes an uploaded file that no message used.
    pub async fn discard(&self, upload: &Upload) -> Result<()> {
        let name: Vec<_> = upload.uploaded_filename.split('/').map(encode).collect();
        let path = format!("/attachments/{}", name.join("/"));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Edits a message's text; with `keep`, its files become only those
    /// named, by id, as Discord's client sends an edit that took some off.
    pub async fn edit(
        &self,
        channel: &str,
        message: &str,
        content: &str,
        keep: Option<&[String]>,
    ) -> Result<Value> {
        let path = format!("/channels/{channel}/messages/{message}");
        let mut body = json!({"content": content});
        if let Some(keep) = keep {
            body["attachments"] = keep.iter().map(|id| json!({"id": id})).collect();
        }
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Edits a message's text, keeping the files named in `keep` by id and
    /// adding `uploads` after them: each named as a new message names its
    /// uploads, by its place among them, which no file's id can be.
    pub async fn edit_adding(
        &self,
        channel: &str,
        message: &str,
        content: &str,
        keep: &[String],
        uploads: &[Upload],
    ) -> Result<Value> {
        let path = format!("/channels/{channel}/messages/{message}");
        let mut files: Vec<Value> = keep.iter().map(|id| json!({"id": id})).collect();
        if let Value::Array(added) = attachments(uploads) {
            files.extend(added);
        }
        let body = json!({"content": content, "attachments": files});
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Deletes a message. One Discord no longer has is as good as deleted:
    /// another client, or a moderator, got there first.
    pub async fn delete(&self, channel: &str, message: &str) -> Result<()> {
        match self.delete_there(channel, message).await {
            Err(error)
                if error
                    .downcast_ref::<Refused>()
                    .is_some_and(|refused| refused.0 == StatusCode::NOT_FOUND) =>
            {
                Ok(())
            }
            deleted => deleted,
        }
    }

    /// Deletes a message, and fails with Discord's 404 when it was gone
    /// already: for a purge, which counts those it deleted itself.
    pub async fn delete_there(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Deletes 2 to 100 messages of one server channel at once, none of
    /// them older than two weeks: Discord takes it from a bot with Manage
    /// Messages there, and refuses it otherwise.
    pub async fn bulk_delete(&self, channel: &str, messages: &[String]) -> Result<()> {
        let path = format!("/channels/{channel}/messages/bulk-delete");
        let body = json!({ "messages": messages });
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Whether this login is a bot's.
    pub fn bot_login(&self) -> bool {
        crate::botlogin::is_bot(&self.token())
    }

    /// Marks a channel read up to `message`, as the official client does
    /// when a channel is on screen.
    pub async fn ack(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}/ack");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        // Days since Discord's epoch.
        let days = (crate::message::snowflake_at(now) >> 22) / 86_400_000;
        let body = json!({"token": null, "last_viewed": days});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// Marks a channel unread from the message after `message`, with
    /// `mentions` of those after it calling on this account, as Mark Unread
    /// in Discord's client does: a manual acknowledgement, which Discord
    /// sends back as `MESSAGE_ACK` with `manual`.
    pub async fn ack_manual(&self, channel: &str, message: &str, mentions: u64) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}/ack");
        let body = json!({"manual": true, "mention_count": mentions});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// Marks channels read, each up to its message, in one request, as the
    /// official client does for a whole server; at most [`ACK_BULK_LIMIT`].
    pub async fn ack_bulk(&self, reads: &[(String, String)]) -> Result<()> {
        let read_states: Vec<Value> = reads
            .iter()
            .map(|(channel, message)| json!({"channel_id": channel, "message_id": message}))
            .collect();
        let body = json!({"read_states": read_states});
        self.empty(with_json(
            self.request(Method::POST, "/read-states/ack-bulk"),
            &body,
        ))
        .await
    }

    /// Adds or removes this account's reaction; `emoji` is the emoji itself
    /// or `name:id` for a custom one.
    pub async fn react(&self, channel: &str, message: &str, emoji: &str, add: bool) -> Result<()> {
        let path = format!(
            "/channels/{channel}/messages/{message}/reactions/{}/@me?location=Message&type=0",
            encode(emoji)
        );
        let method = if add { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Adds or removes this account's super reaction (type 1, as Discord's
    /// client sends it); `emoji` is as [`Self::react`] takes it. It takes
    /// Nitro.
    pub async fn super_react(
        &self,
        channel: &str,
        message: &str,
        emoji: &str,
        add: bool,
    ) -> Result<()> {
        let base = format!(
            "/channels/{channel}/messages/{message}/reactions/{}",
            encode(emoji)
        );
        if add {
            self.empty(self.request(Method::PUT, &format!("{base}/@me?location=Message&type=1")))
                .await
        } else {
            self.empty(self.request(
                Method::DELETE,
                &format!("{base}/1/@me?location=Message&burst=true"),
            ))
            .await
        }
    }

    /// Removes `user`'s reaction to a message, which takes Manage Messages
    /// for anyone else's; `emoji` is as [`Self::react`] takes it.
    pub async fn remove_reaction(
        &self,
        channel: &str,
        message: &str,
        emoji: &str,
        user: &str,
    ) -> Result<()> {
        let path = format!(
            "/channels/{channel}/messages/{message}/reactions/{}/0/{user}?location=Message&burst=false",
            encode(emoji)
        );
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Removes every reaction to a message, or with `emoji` (as
    /// [`Self::react`] takes it) every one of that emoji, as Discord's
    /// Remove All Reactions and Remove Reactions do; it takes Manage
    /// Messages.
    pub async fn remove_reactions(
        &self,
        channel: &str,
        message: &str,
        emoji: Option<&str>,
    ) -> Result<()> {
        let mut path = format!("/channels/{channel}/messages/{message}/reactions");
        if let Some(emoji) = emoji {
            let _ = write!(path, "/{}", encode(emoji));
        }
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Sets a message's flags, as Discord's client does to remove its
    /// embeds (`SUPPRESS_EMBEDS`): its author's, or anyone's with Manage
    /// Messages.
    pub async fn set_message_flags(&self, channel: &str, message: &str, flags: u64) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}");
        let body = json!({"flags": flags});
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
            .map(drop)
    }

    /// Who reacted to a message with `emoji` (itself, or `name:id` for a
    /// custom one), or with `burst` gave its super reaction, as user
    /// objects: up to `limit`, by user id, after the user `after`. See
    /// <https://docs.discord.com/developers/resources/message#get-reactions>.
    pub async fn reactors(
        &self,
        channel: &str,
        message: &str,
        emoji: &str,
        burst: bool,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Value>> {
        let mut path = format!(
            "/channels/{channel}/messages/{message}/reactions/{}?limit={limit}&type={}",
            encode(emoji),
            u8::from(burst)
        );
        if let Some(after) = after {
            let _ = write!(path, "&after={after}");
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(users) => Ok(users),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// Votes for `answers` of a message's poll in place of this account's
    /// earlier vote; none takes the vote back.
    pub async fn vote(&self, channel: &str, message: &str, answers: &[u64]) -> Result<()> {
        let path = format!("/channels/{channel}/polls/{message}/answers/@me");
        let body = json!({"answer_ids": answers});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Closes this account's poll now. Discord sends the message again,
    /// closed, as a MESSAGE_UPDATE.
    pub async fn end_poll(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/polls/{message}/expire");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Who voted for `answer` of a message's poll, as user objects: up to
    /// `limit`, at most 100, by user id, after the user `after`.
    pub async fn voters(
        &self,
        channel: &str,
        message: &str,
        answer: u64,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Value>> {
        let mut path =
            format!("/channels/{channel}/polls/{message}/answers/{answer}?limit={limit}");
        if let Some(after) = after {
            let _ = write!(path, "&after={after}");
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Object(mut answer) => match answer.remove("users") {
                Some(Value::Array(users)) => Ok(users),
                _ => bail!("could not understand Discord's answer"),
            },
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// Opens the DM with `user`, or finds the one already open; returns its channel id.
    pub async fn open_dm(&self, user: &str) -> Result<String> {
        let channel = self.open_dm_channel(user).await?;
        channel["id"]
            .as_str()
            .map(str::to_owned)
            .context("Discord didn't open the DM.")
    }

    /// The DM with `user` as Discord opens it: its channel object. A bot
    /// names the person as `recipient_id`, as Discord documents for bots.
    pub async fn open_dm_channel(&self, user: &str) -> Result<Value> {
        let body = if crate::botlogin::is_bot(&self.token()) {
            json!({"recipient_id": user})
        } else {
            json!({"recipients": [user]})
        };
        let channel = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/channels"),
                &body,
            ))
            .await?;
        anyhow::ensure!(channel["id"].is_string(), "Discord didn't open the DM.");
        Ok(channel)
    }

    /// Makes a group DM with `recipients`, as adding friends to a one-to-one
    /// DM does, which stays as it was; returns its channel id.
    pub async fn create_group(&self, recipients: &[String]) -> Result<String> {
        let body = json!({"recipients": recipients});
        let channel = self
            .json(with_json(
                self.request(Method::POST, "/users/@me/channels"),
                &body,
            ))
            .await?;
        channel["id"]
            .as_str()
            .map(str::to_owned)
            .context("Discord didn't make the group.")
    }

    /// Adds `user` to a group DM.
    pub async fn add_recipient(&self, channel: &str, user: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/{user}");
        self.empty(with_json(self.request(Method::PUT, &path), &json!({})))
            .await
    }

    /// Takes `user` out of a group DM, as only its owner may; Discord
    /// answers with CHANNEL_RECIPIENT_REMOVE.
    pub async fn remove_recipient(&self, channel: &str, user: &str) -> Result<()> {
        let path = format!("/channels/{channel}/recipients/{user}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Gives a group DM to `user`, one of its recipients, as only its owner
    /// may: `PATCH /channels/{id}` with `{"owner": user}`. Discord answers
    /// with CHANNEL_UPDATE, whose `owner_id` is theirs.
    pub async fn set_group_owner(&self, channel: &str, user: &str) -> Result<()> {
        self.edit_channel(channel, &json!({ "owner": user })).await
    }

    /// Pins a message to its channel's pinned messages, or unpins it.
    pub async fn pin(&self, channel: &str, message: &str, pinned: bool) -> Result<()> {
        let path = format!("/channels/{channel}/messages/pins/{message}");
        let method = if pinned { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// This account's saved messages, as Discord's client lists them for
    /// its inbox's Bookmarks and Reminders: `GET /users/@me/saved-messages`,
    /// whose `results` each hold the message (none once it was deleted, or
    /// can't be seen any more) and its `save_data`: `channel_id`,
    /// `message_id`, `guild_id`, `saved_at` and `due_at`, set for a
    /// reminder.
    pub async fn saved_messages(&self) -> Result<Vec<Value>> {
        let mut answer = self
            .json(self.request(Method::GET, "/users/@me/saved-messages"))
            .await?;
        match answer["results"].take() {
            Value::Array(results) => Ok(results),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// Bookmarks a message, as Discord's Bookmark Message does: `PUT
    /// /users/@me/saved-messages/{channel}/{message}` with no `due_at`; or
    /// takes the bookmark away with `DELETE` on the same path. Discord
    /// answers with SAVED_MESSAGE_CREATE or SAVED_MESSAGE_DELETE.
    pub async fn bookmark(&self, channel: &str, message: &str, saved: bool) -> Result<()> {
        let path = format!("/users/@me/saved-messages/{channel}/{message}");
        if saved {
            self.empty(with_json(self.request(Method::PUT, &path), &json!({})))
                .await
        } else {
            self.empty(self.request(Method::DELETE, &path)).await
        }
    }

    /// Sets a reminder on a message, as Discord's Remind Me does, or moves
    /// it to another time, as its Snooze Reminder does: `PUT
    /// /users/@me/saved-messages/{channel}/{message}` with `due_at`, an
    /// ISO 8601 time. Discord answers with SAVED_MESSAGE_CREATE; a
    /// reminder is taken away as a bookmark is.
    pub async fn remind(&self, channel: &str, message: &str, due_at: &str) -> Result<()> {
        let path = format!("/users/@me/saved-messages/{channel}/{message}");
        self.empty(with_json(
            self.request(Method::PUT, &path),
            &json!({ "due_at": due_at }),
        ))
        .await
    }

    /// Publishes a message of an announcement channel to the servers that
    /// follow it; Discord answers with the message, flagged CROSSPOSTED,
    /// and sends MESSAGE_UPDATE.
    pub async fn crosspost(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}/crosspost");
        self.json(self.request(Method::POST, &path)).await.map(drop)
    }

    /// Follows an announcement channel into `webhook_channel`, where a
    /// webhook Discord makes posts what it publishes.
    pub async fn follow_channel(&self, channel: &str, webhook_channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/followers");
        let body = serde_json::json!({ "webhook_channel_id": webhook_channel });
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// A page of a channel's pinned messages, the latest pinned first, up to
    /// [`PAGE`]: those pinned before `before` when it's given; and where the
    /// next page starts, when there is one.
    pub async fn pins(
        &self,
        channel: &str,
        before: Option<&str>,
    ) -> Result<(Vec<Value>, Option<String>)> {
        let mut path = format!("/channels/{channel}/messages/pins?limit={PAGE}");
        if let Some(before) = before {
            let _ = write!(path, "&before={}", encode(before));
        }
        let mut answer = self.json(self.request(Method::GET, &path)).await?;
        let more = answer["has_more"].as_bool().unwrap_or_default();
        match answer["items"].take() {
            Value::Array(items) => {
                let next = items
                    .last()
                    .filter(|_| more)
                    .and_then(|item| item["pinned_at"].as_str())
                    .map(str::to_owned);
                let messages = items
                    .into_iter()
                    .map(|mut item| item["message"].take())
                    .collect();
                Ok((messages, next))
            }
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// Discord's answer to a search of messages in `sort`'s order, from the
    /// `offset`th; see [`crate::service::Found`]. With a server, it searches
    /// the server, in the channels `params` names with `channel_id`, or all
    /// of them; without one, the DM `channel`. `params` are the rest of the
    /// query string, such as `content`, `author_id` and `has`, each name
    /// repeated for several values, as Discord's client sends them. After
    /// Discord answered that it's still indexing, `attempts` counts the
    /// answers so far, which the client sends again with each try.
    pub async fn search(
        &self,
        guild: Option<&str>,
        channel: &str,
        params: &[(&str, String)],
        sort: search::Sort,
        offset: u32,
        attempts: u32,
    ) -> Result<Searched> {
        let mut query = String::new();
        for (name, value) in params.iter().chain(&sort.params()) {
            let _ = write!(query, "{name}={}&", encode(value));
        }
        let _ = write!(query, "offset={offset}");
        if attempts > 0 {
            let _ = write!(query, "&attempts={attempts}");
        }
        let path = match guild {
            Some(guild) => format!("/guilds/{guild}/messages/search?{query}"),
            None => format!("/channels/{channel}/messages/search?{query}"),
        };
        let response = self.execute(self.request(Method::GET, &path)).await?;
        if response.status() == StatusCode::ACCEPTED {
            // The client reads whole seconds from the header, as parseInt.
            let seconds = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| {
                    let digits = value.trim().split('.').next()?;
                    digits.parse::<u64>().ok()
                });
            return Ok(Searched::Indexing(seconds));
        }
        let body = response
            .bytes()
            .await
            .context("could not read Discord's answer")?;
        let page =
            serde_json::from_slice(&body).context("could not understand Discord's answer")?;
        Ok(Searched::Page(page))
    }

    /// Discord's answer to a search of a channel's threads, as its client's
    /// list of threads asks: the archived ones, the newest message first,
    /// [`THREAD_PAGE`] from the `offset`th; or with a `name`, those of
    /// either kind it matches.
    pub async fn search_threads(
        &self,
        channel: &str,
        name: Option<&str>,
        offset: u32,
    ) -> Result<Value> {
        let path = match name {
            Some(name) => format!(
                "/channels/{channel}/threads/search?name={}&tag_setting=match_some",
                encode(name)
            ),
            None => format!(
                "/channels/{channel}/threads/search?archived=true&sort_by=last_message_time\
                 &sort_order=desc&limit={THREAD_PAGE}&tag_setting=match_some&offset={offset}"
            ),
        };
        self.json(self.request(Method::GET, &path)).await
    }

    /// Starts a thread in `channel`, from its `message` or from none, with
    /// `body` as Discord's client sends it; the thread's channel object.
    /// Discord sends THREAD_CREATE, and adds this account to it.
    pub async fn create_thread(
        &self,
        channel: &str,
        message: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let path = match message {
            Some(message) => format!("/channels/{channel}/messages/{message}/threads"),
            None => format!("/channels/{channel}/threads"),
        };
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Posts in a forum, as Discord's client does: a thread named `title`,
    /// archiving after `archive_after` minutes of quiet, with the forum's
    /// tags by id and a first message of `content` and uploaded files. The
    /// post's channel object; Discord sends THREAD_CREATE and the message.
    pub async fn create_post(
        &self,
        forum: &str,
        title: &str,
        archive_after: u16,
        tags: &[String],
        content: &str,
        uploads: &[Upload],
    ) -> Result<Value> {
        let path = format!("/channels/{forum}/threads?use_nested_fields=true");
        self.json(with_json(
            self.request(Method::POST, &path),
            &post_body(title, archive_after, tags, content, uploads),
        ))
        .await
    }

    /// The first and newest messages of a forum's posts, and who started
    /// them, by post: `{"threads": {id: {"first_message", ...}}}`. Discord's
    /// client asks for at most [`POSTS_PER_ASK`] at a time.
    pub async fn post_data(&self, forum: &str, posts: &[&str]) -> Result<Value> {
        let path = format!("/channels/{forum}/post-data");
        let body = serde_json::json!({ "thread_ids": posts });
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Joins a thread, or leaves it with `join` false, as Discord's client
    /// does: a POST to join, though the docs say PUT, and `location` saying
    /// where in the client, such as "Context Menu". Discord answers with
    /// THREAD_MEMBERS_UPDATE.
    pub async fn thread_member(&self, thread: &str, join: bool, location: &str) -> Result<()> {
        let path = format!(
            "/channels/{thread}/thread-members/@me?location={}",
            encode(location)
        );
        let method = if join { Method::POST } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Changes this account's settings in a thread it's in, as `body` says:
    /// its mute or its notification flags. Discord answers with the thread
    /// member, or 204 when nothing changed, and sends THREAD_MEMBER_UPDATE.
    pub async fn thread_settings(&self, thread: &str, body: &Value) -> Result<()> {
        let path = format!("/channels/{thread}/thread-members/@me/settings");
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Shows others that this account is typing in `channel`.
    pub async fn typing(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/typing");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Sends `user` a friend request. `place` is where in Discord's client this
    /// happens, which it tells Discord with each change to a relationship, such
    /// as "User Profile" or "Friends".
    pub async fn add_friend(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let request = with_json(self.request(Method::PUT, &path), &json!({}));
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Sends `user`, whom Discord suggested, a friend request from the
    /// suggestions.
    pub(crate) async fn add_suggested_friend(&self, user: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let body = json!({ "from_friend_suggestion": true });
        let request = with_json(self.request(Method::PUT, &path), &body);
        self.empty(request.header("X-Context-Properties", context("Friends")))
            .await
    }

    /// Accepts the friend request `user` sent this account. Discord wants it
    /// said that a stranger's request is welcome: one from someone with no
    /// friend and no small server in common needs `confirm_stranger_request`,
    /// and is refused with 80013 without it.
    pub async fn accept_friend(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let body = json!({ "confirm_stranger_request": true });
        let request = with_json(self.request(Method::PUT, &path), &body);
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Sends a friend request to whoever has `username`.
    pub async fn add_friend_by_username(&self, username: &str) -> Result<()> {
        let body = json!({"username": username, "discriminator": null});
        let request = with_json(
            self.request(Method::POST, "/users/@me/relationships"),
            &body,
        );
        self.empty(request.header("X-Context-Properties", context("Add Friend")))
            .await
    }

    /// The GIF picker's home: trending terms, each with a GIF, and trending GIFs.
    pub async fn gifs_trending(&self) -> Result<Value> {
        let path = format!(
            "/gifs/trending?media_format={}&locale={}",
            crate::gifs::MEDIA_FORMAT,
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// The GIFs trending now, for the picker's "Trending GIFs".
    pub async fn gifs_trending_gifs(&self) -> Result<Value> {
        let path = format!(
            "/gifs/trending-gifs?media_format={}&locale={}",
            crate::gifs::MEDIA_FORMAT,
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// GIFs for `query`, as many as Discord gives at once.
    pub async fn gifs_search(&self, query: &str) -> Result<Value> {
        let path = format!(
            "/gifs/search?q={}&media_format={}&locale={}",
            encode(query),
            crate::gifs::MEDIA_FORMAT,
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Terms like `query` to search for instead.
    pub async fn gifs_suggest(&self, query: &str, limit: u32) -> Result<Value> {
        let path = format!(
            "/gifs/suggest?q={}&limit={limit}&locale={}",
            encode(query),
            crate::gifs::LOCALE
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Tells the provider which GIF a search for `query` led to.
    pub async fn gif_select(&self, id: &str, query: &str) -> Result<()> {
        let body = json!({"id": id, "q": query});
        self.empty(with_json(self.request(Method::POST, "/gifs/select"), &body))
            .await
    }

    /// The account's settings, `PreloadedUserSettings`, in base64.
    pub async fn user_settings(&self) -> Result<String> {
        let answer = self
            .json(self.request(Method::GET, "/users/@me/settings-proto/1"))
            .await?;
        Ok(answer["settings"].as_str().unwrap_or_default().to_owned())
    }

    /// Replaces the top-level fields `settings`, base64
    /// `PreloadedUserSettings`, holds, each whole.
    pub async fn set_user_settings(&self, settings: &str) -> Result<()> {
        let body = json!({"settings": settings});
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/settings-proto/1"),
            &body,
        ))
        .await
        .map(drop)
    }

    /// The account's second settings, `FrecencyUserSettings`, in base64.
    pub async fn frecency_settings(&self) -> Result<String> {
        let answer = self
            .json(self.request(Method::GET, "/users/@me/settings-proto/2"))
            .await?;
        Ok(answer["settings"].as_str().unwrap_or_default().to_owned())
    }

    /// Replaces the fields `settings`, base64 `FrecencyUserSettings`, holds.
    pub async fn set_frecency_settings(&self, settings: &str) -> Result<()> {
        let body = json!({"settings": settings});
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/settings-proto/2"),
            &body,
        ))
        .await
        .map(drop)
    }

    /// The services linked to this account, as READY's `connected_accounts`.
    pub(crate) async fn connections(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/connections"))
            .await
    }

    /// Shows the connection `id` of `kind` on the profile or not, or another
    /// of its choices, as `body` says; the connection as changed comes back.
    pub(crate) async fn change_connection(
        &self,
        kind: &str,
        id: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/users/@me/connections/{}/{}", encode(kind), encode(id));
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Unlinks the connection `id` of `kind`.
    pub(crate) async fn delete_connection(&self, kind: &str, id: &str) -> Result<()> {
        let path = format!("/users/@me/connections/{}/{}", encode(kind), encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The page on `kind`'s service that links an account of it.
    pub(crate) async fn authorize_connection(&self, kind: &str) -> Result<String> {
        let path = format!("/connections/{}/authorize", encode(kind));
        let answer = self.json(self.request(Method::GET, &path)).await?;
        answer["url"]
            .as_str()
            .map(str::to_owned)
            .context("Discord's answer had no page")
    }

    /// The applications this account authorized.
    pub(crate) async fn oauth_tokens(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/oauth2/tokens")).await
    }

    /// Revokes the authorization `id`.
    pub(crate) async fn delete_oauth_token(&self, id: &str) -> Result<()> {
        let path = format!("/oauth2/tokens/{}", encode(id));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// This account's Server Boosts, used or not.
    pub(crate) async fn boost_slots(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/guilds/premium/subscription-slots"))
            .await
    }

    /// The boosts given to the server `guild`, those that ended included.
    pub(crate) async fn guild_boosts(&self, guild: &str) -> Result<Value> {
        let path = format!(
            "/guilds/{}/premium/subscriptions?include_ended=true",
            encode(guild)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// The perks the boosts of the server `guild` are spent on.
    pub(crate) async fn guild_powerups(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{}/powerups", encode(guild));
        self.json(self.request(Method::GET, &path)).await
    }

    /// Puts the boosts `slots` on the server `guild`, moving them from
    /// where they were; the server's boosts made come back.
    pub(crate) async fn apply_boosts(&self, guild: &str, slots: &[&str]) -> Result<Value> {
        let path = format!("/guilds/{}/premium/subscriptions", encode(guild));
        let body = json!({"user_premium_guild_subscription_slot_ids": slots});
        self.json(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Cancels the boost `slot` at the end of the billing period, or keeps
    /// it again; the slot as changed comes back.
    pub(crate) async fn cancel_boost_slot(&self, slot: &str, cancel: bool) -> Result<Value> {
        let path = format!(
            "/users/@me/guilds/premium/subscription-slots/{}/{}",
            encode(slot),
            if cancel { "cancel" } else { "uncancel" }
        );
        self.json(with_json(self.request(Method::POST, &path), &json!({})))
            .await
    }

    /// The entitlements this account may give away.
    pub(crate) async fn giftable_entitlements(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/entitlements/gifts"))
            .await
    }

    /// The gift links this account made.
    pub(crate) async fn gift_codes(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/entitlements/gift-codes"))
            .await
    }

    /// Makes a gift link for one of the gifts of `sku` and `plan`.
    pub(crate) async fn create_gift_code(&self, sku: &str, plan: Option<&str>) -> Result<Value> {
        let mut body = json!({"sku_id": sku});
        if let Some(plan) = plan {
            body["subscription_plan_id"] = json!(plan);
        }
        self.json(with_json(
            self.request(Method::POST, "/users/@me/entitlements/gift-codes"),
            &body,
        ))
        .await
    }

    /// Revokes the gift link `code` this account made.
    pub(crate) async fn revoke_gift_code(&self, code: &str) -> Result<()> {
        let path = format!("/users/@me/entitlements/gift-codes/{}", encode(code));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// This account's quests: `quests`, `excluded_quests` and
    /// `quest_enrollment_blocked_until`.
    pub(crate) async fn quests(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/quests/@me")).await
    }

    /// A quest's config alone (`GET /quests/{id}`), as for one of
    /// `excluded_quests`; the quest must be active.
    pub(crate) async fn quest_config(&self, quest: &str) -> Result<Value> {
        let path = format!("/quests/{}", encode(quest));
        self.json(self.request(Method::GET, &path)).await
    }

    /// The quests whose rewards this account claimed.
    pub(crate) async fn claimed_quests(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/quests/@me/claimed"))
            .await
    }

    /// Accepts the quest `quest` from the content area `location`; its user
    /// status comes back.
    pub(crate) async fn enroll_quest(&self, quest: &str, location: u8) -> Result<Value> {
        let path = format!("/quests/{}/enroll", encode(quest));
        let body = json!({"location": location});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Claims a completed quest's reward for `platform`, from the content
    /// area `location`. Discord may ask for a [`Captcha`] first, whose
    /// solution goes with the next try.
    pub(crate) async fn claim_quest_reward(
        &self,
        quest: &str,
        platform: u8,
        location: u8,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let path = format!("/quests/{}/claim-reward", encode(quest));
        let body = json!({"platform": platform, "location": location});
        let mut request = with_json(self.request(Method::POST, &path), &body);
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.json_unless_solved(request, solved.is_some()).await
    }

    /// The reward code this account claimed for a quest.
    pub(crate) async fn quest_reward_code(&self, quest: &str) -> Result<Value> {
        let path = format!("/quests/{}/reward-code", encode(quest));
        self.json(self.request(Method::GET, &path)).await
    }

    /// A heartbeat of a quest played or streamed on this computer: `body`
    /// holds `application_id` or `stream_key`, and `terminal`. The user
    /// status comes back.
    pub(crate) async fn quest_heartbeat(&self, quest: &str, body: &Value) -> Result<Value> {
        let path = format!("/quests/{}/heartbeat", encode(quest));
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// How far into a video quest's video this account watched, in whole
    /// seconds; the user status comes back.
    pub(crate) async fn quest_video_progress(&self, quest: &str, timestamp: u64) -> Result<Value> {
        let path = format!("/quests/{}/video-progress", encode(quest));
        let body = json!({"timestamp": timestamp});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Dismisses a quest from the content area `content`, such as the
    /// Quest bar (1); the user status comes back.
    pub(crate) async fn dismiss_quest_content(&self, quest: &str, content: u8) -> Result<Value> {
        let path = format!(
            "/quests/{}/dismissible-content/{content}/dismiss",
            encode(quest)
        );
        self.json(with_json(self.request(Method::POST, &path), &json!({})))
            .await
    }

    /// A token for the linked Spotify account `id`, which Discord renews.
    pub(crate) async fn spotify_access_token(&self, id: &str) -> Result<String> {
        let path = format!("/users/@me/connections/spotify/{}/access-token", encode(id));
        let answer = self.json(self.request(Method::GET, &path)).await?;
        answer["access_token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord's answer had no token")
    }

    /// Ignores a friend request, cancels one, or ends a friendship.
    pub async fn remove_relationship(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let request = self.request(Method::DELETE, &path);
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Blocks `user`, which ends a friendship or friend request with them.
    pub async fn block(&self, user: &str, place: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let request = with_json(self.request(Method::PUT, &path), &json!({"type": 2}));
        self.empty(request.header("X-Context-Properties", context(place)))
            .await
    }

    /// Ignores `user`, or stops ignoring them: Discord hides their messages
    /// and quiets their DMs, and they aren't told.
    pub async fn ignore(&self, user: &str, ignore: bool) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}/ignore");
        let method = if ignore { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Sets the nickname this account gives a friend, or clears it with an
    /// empty one.
    pub async fn set_friend_nickname(&self, user: &str, nickname: &str) -> Result<()> {
        let path = format!("/users/@me/relationships/{user}");
        let nickname = (!nickname.is_empty()).then_some(nickname);
        let body = json!({"nickname": nickname});
        self.empty(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// This account's note on `user`; empty when it has none.
    pub async fn note(&self, user: &str) -> Result<String> {
        let path = format!("/users/@me/notes/{user}");
        match self.json(self.request(Method::GET, &path)).await {
            Ok(answer) => Ok(answer["note"].as_str().unwrap_or_default().to_owned()),
            // Discord keeps no empty notes.
            Err(error)
                if matches!(
                    error.downcast_ref::<Refused>(),
                    Some(Refused(StatusCode::NOT_FOUND))
                ) =>
            {
                Ok(String::new())
            }
            Err(error) => Err(error),
        }
    }

    /// Sets this account's note on `user`, or removes it with an empty one.
    pub async fn set_note(&self, user: &str, note: &str) -> Result<()> {
        let path = format!("/users/@me/notes/{user}");
        let body = json!({"note": note});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Closes a DM, which leaves the DM list until either side writes again.
    pub async fn close_dm(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}");
        self.json(self.request(Method::DELETE, &path))
            .await
            .map(drop)
    }

    /// Leaves a group DM; with `silent`, as its dialog's "Leave without
    /// notifying other members" does, Discord posts no message that this
    /// account left. Discord's client sends `silent` either way.
    pub async fn leave_group(&self, channel: &str, silent: bool) -> Result<()> {
        let path = format!("/channels/{channel}?silent={silent}");
        self.json(self.request(Method::DELETE, &path))
            .await
            .map(drop)
    }

    /// Leaves up to [`BULK_LEAVE_MOST`] group DMs at once, telling none of
    /// their members, as Clean Up Inactive Group DMs does. Discord sends
    /// a CHANNEL_DELETE for each.
    pub async fn bulk_leave_groups(&self, channels: &[String]) -> Result<()> {
        let body = json!({ "channel_ids": channels });
        self.empty(with_json(
            self.request(Method::POST, "/users/@me/channels/bulk-leave"),
            &body,
        ))
        .await
    }

    /// Makes an invite link to a group DM, as its Add Friends popout's "Or,
    /// send an invite link" does: a group's invite takes only `max_age`,
    /// and lasts [`GROUP_INVITE_AGE`]; its code.
    pub async fn create_group_invite(&self, channel: &str) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let body = json!({ "max_age": GROUP_INVITE_AGE });
        self.invite(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Changes this account's notification settings for a server, or with
    /// [`crate::ready::PRIVATE`] its DMs, by `body`, a partial settings
    /// object; see [`crate::notifications::Change::body`]. Discord answers
    /// with USER_GUILD_SETTINGS_UPDATE too.
    pub async fn guild_settings(&self, guild: &str, body: &Value) -> Result<()> {
        let path = format!("/users/@me/guilds/{guild}/settings");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
            .map(drop)
    }

    /// Changes this account's settings for one or more servers, never its
    /// DMs, by `body`, `{"guilds": {"<id>": <partial settings>}}`, as
    /// Discord's client does; see [`crate::notifications::flags_body`].
    /// Discord answers with USER_GUILD_SETTINGS_UPDATE for each server.
    pub async fn guilds_settings(&self, body: &Value) -> Result<()> {
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/guilds/settings"),
            body,
        ))
        .await
        .map(drop)
    }

    // A server member's menu: nicknames, roles and moderation. Each fires
    // GUILD_MEMBER_UPDATE, or for a kick GUILD_MEMBER_REMOVE and a ban
    // GUILD_BAN_ADD; see <https://docs.discord.food/resources/guild>.

    /// Sets the nickname of `user` in a server, or with none this account's
    /// own, which takes Change Nickname rather than Manage Nicknames; empty
    /// resets it.
    pub async fn set_member_nick(&self, guild: &str, user: Option<&str>, nick: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{}", user.unwrap_or("@me"));
        let body = json!({"nick": (!nick.is_empty()).then_some(nick)});
        self.empty(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Changes this account's member object in a server: its nickname and
    /// server avatar, as Discord's per-server profile editor sends them.
    /// Discord answers with the member, and GUILD_MEMBER_UPDATE.
    pub async fn modify_member_me(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/members/@me");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Changes this account's profile in a server: its banner, bio and
    /// pronouns. Discord answers with the profile, and no gateway event.
    pub async fn modify_guild_profile(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/profile/@me");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Turns a confirmation into the token a request held back for
    /// two-factor authentication goes again with: `data` is the code, the
    /// password or the backup code, by `method`.
    pub async fn finish_mfa(
        &self,
        ticket: &str,
        method: mfa::Method,
        data: &str,
    ) -> Result<String> {
        let body = json!({"ticket": ticket, "mfa_type": method.name(), "data": data});
        let answer = self
            .json(with_json(self.request(Method::POST, "/mfa/finish"), &body))
            .await?;
        answer["token"]
            .as_str()
            .map(str::to_owned)
            .context("Discord gave no token for the confirmation")
    }

    /// Has Discord text a code for a ticket, a request's or a sign-in's or
    /// password reset's (`POST /auth/mfa/sms/send`, which takes no login);
    /// it answers with the phone number it went to, partly hidden.
    pub async fn send_mfa_sms(&self, ticket: &str) -> Result<String> {
        let body = json!({"ticket": ticket});
        let answer = self
            .json(with_json(
                self.sign_in(Method::POST, "/auth/mfa/sms/send").await,
                &body,
            ))
            .await?;
        Ok(answer["phone"].as_str().unwrap_or_default().to_owned())
    }

    /// A server's profile, as its settings' Server Profile page and a server
    /// tag's card show it: its name, icon and description, among more.
    pub async fn server_profile(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/profile");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Changes a server's profile, as Server Profile's Save Changes does;
    /// it takes Manage Server. Discord answers with the profile, and
    /// GUILD_UPDATE.
    pub async fn modify_server_profile(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/profile");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A server's Custom Invite Link, as Boost Perks shows it: its code and
    /// uses. It takes Manage Server and the `VANITY_URL` feature.
    pub async fn vanity_url(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/vanity-url");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Sets a server's Custom Invite Link, or takes it off with `None`, as
    /// Boost Perks' Save Changes does; it takes Manage Server and Create
    /// Invite, and may ask for two-factor authentication. Discord answers
    /// with the code and its uses, and GUILD_UPDATE.
    pub async fn modify_vanity_url(&self, guild: &str, code: Option<&str>) -> Result<Value> {
        let path = format!("/guilds/{guild}/vanity-url");
        let body = json!({ "code": code });
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// A server's guild object, with its settings.
    pub async fn guild(&self, guild: &str) -> Result<Value> {
        self.json(self.request(Method::GET, &format!("/guilds/{guild}")))
            .await
    }

    /// Changes a server's settings, as Discord's Engagement, Boost Perks and
    /// Safety Setup pages do; it takes Manage Server. Discord answers with
    /// the guild, and GUILD_UPDATE.
    pub async fn modify_guild(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Server, Some(guild), body);
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A server's widget settings, `{enabled, channel_id}`, as Engagement's
    /// Server Widget shows them; takes Manage Server.
    pub async fn guild_widget(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/widget");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Turns a server's widget on or off, or sets its invite channel.
    pub async fn modify_guild_widget(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/widget");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A server's templates, at most one, as Server Template shows them;
    /// takes Manage Server.
    pub async fn guild_templates(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a template of a server, as Generate Template does.
    pub async fn create_guild_template(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates");
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes a template's title and description.
    pub async fn modify_guild_template(
        &self,
        guild: &str,
        code: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates/{code}");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Brings a template up to the server as it now is, as Sync Template
    /// does.
    pub async fn sync_guild_template(&self, guild: &str, code: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/templates/{code}");
        self.json(self.request(Method::PUT, &path)).await
    }

    pub async fn delete_guild_template(&self, guild: &str, code: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/templates/{code}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A Community server's Welcome Screen; takes Manage Server while it's
    /// off.
    pub async fn welcome_screen(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/welcome-screen");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Changes a server's Welcome Screen: `enabled`, `description` and
    /// `welcome_channels`.
    pub async fn modify_welcome_screen(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/welcome-screen");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Sets a server's onboarding whole, as Onboarding's Save Changes does:
    /// `prompts`, `default_channel_ids`, `enabled` and `mode`.
    pub async fn modify_onboarding(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/onboarding");
        self.json(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// A server's Server Guide (`new-member-welcome`), or `null` when it
    /// has none (204).
    pub async fn new_member_welcome(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/new-member-welcome");
        self.json_or_null(self.request(Method::GET, &path)).await
    }

    /// This account's progress through a server's Server Guide tasks, or
    /// `null` (204).
    pub async fn new_member_actions(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/new-member-actions");
        self.json_or_null(self.request(Method::GET, &path)).await
    }

    /// Marks one of a Server Guide's tasks done for this account, by its
    /// channel.
    pub async fn complete_new_member_action(&self, guild: &str, channel: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/new-member-action/{channel}");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Withdraws this account's application to join a server, as Discord's
    /// Withdraw does.
    pub async fn withdraw_join_request(&self, guild: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/requests/@me");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Up to [`BANS_PAGE`] of a server's bans, after a user's id, as Bans
    /// fetches them; it takes Ban Members or View Audit Log.
    pub async fn bans(&self, guild: &str, after: Option<&str>) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/bans?limit={BANS_PAGE}");
        if let Some(after) = after {
            let _ = write!(path, "&after={after}");
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's bans of users named like `query`, or by id, up to 10,
    /// as Bans' search asks; `user_ids` repeats for each.
    pub async fn search_bans(
        &self,
        guild: &str,
        query: Option<&str>,
        user_ids: &[String],
    ) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/bans/search?limit=10");
        if let Some(query) = query {
            let _ = write!(path, "&query={}", encode(query));
        }
        for id in user_ids {
            let _ = write!(path, "&user_ids={}", encode(id));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// Lifts a ban, as Bans' Revoke Ban does, without a reason; Discord
    /// sends GUILD_BAN_REMOVE.
    pub async fn unban(&self, guild: &str, user: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/bans/{user}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A server's AutoMod rules, as AutoMod lists them; it takes Manage
    /// Server.
    pub async fn automod_rules(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/auto-moderation/rules");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes an AutoMod rule from `body`, answered with the rule, and
    /// AUTO_MODERATION_RULE_CREATE.
    pub async fn create_automod_rule(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/auto-moderation/rules");
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes an AutoMod rule with `body`'s fields, answered with the
    /// rule, and AUTO_MODERATION_RULE_UPDATE.
    pub async fn modify_automod_rule(
        &self,
        guild: &str,
        rule: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/auto-moderation/rules/{rule}");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Deletes an AutoMod rule; Discord answers 204, and
    /// AUTO_MODERATION_RULE_DELETE.
    pub async fn delete_automod_rule(&self, guild: &str, rule: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/auto-moderation/rules/{rule}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A page of a server's audit log, newest first: before an entry's id,
    /// by one user, or of one action, as Audit Log asks, or what was done
    /// to `target` alone, as Mod View asks; it takes View Audit Log.
    pub async fn audit_log(
        &self,
        guild: &str,
        before: Option<&str>,
        user: Option<&str>,
        action: Option<u16>,
        target: Option<&str>,
    ) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/audit-logs?limit={AUDIT_PAGE}");
        if let Some(before) = before {
            let _ = write!(path, "&before={}", encode(before));
        }
        if let Some(user) = user {
            let _ = write!(path, "&user_id={}", encode(user));
        }
        if let Some(action) = action {
            let _ = write!(path, "&action_type={action}");
        }
        if let Some(target) = target {
            let _ = write!(path, "&target_id={}", encode(target));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// Members of a server as Members in its settings searches them, a
    /// chunk at a time: `body` is Discord's `members-search` query. Discord
    /// answers 202 while it indexes the server, with how many seconds to
    /// wait before asking again.
    pub async fn search_members(&self, guild: &str, body: &Value) -> Result<MembersSearch> {
        let path = format!("/guilds/{guild}/members-search");
        let response = self
            .execute(with_json(self.request(Method::POST, &path), body))
            .await?;
        let indexing = response.status() == StatusCode::ACCEPTED;
        let body = response
            .bytes()
            .await
            .context("could not read Discord's answer")?;
        let body: Value =
            serde_json::from_slice(&body).context("could not understand Discord's answer")?;
        Ok(if indexing {
            MembersSearch::Indexing(body["retry_after"].as_f64().unwrap_or(5.0))
        } else {
            MembersSearch::Found(body)
        })
    }

    /// A server's invites, as Invites in its settings lists them; it takes
    /// Manage Server.
    pub async fn guild_invites(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/invites");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A channel's invites, as Invites in its settings lists them; it takes
    /// Manage Channels there.
    pub async fn channel_invites(&self, channel: &str) -> Result<Value> {
        let path = format!("/channels/{channel}/invites");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Revokes an invite, as Invites' X does.
    pub async fn revoke_invite(&self, code: &str) -> Result<()> {
        let path = format!("/invites/{}", encode(code));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A server's custom emoji, each with who uploaded it, as Emoji in its
    /// settings lists them.
    pub async fn guild_emojis(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/emojis");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's preview: its name, its icon, how many of its members are
    /// online, and the features it lists, as Discord's client asks for a
    /// server's card.
    pub async fn guild_preview(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/preview");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Adds a custom emoji: `image` is a data URI. Discord answers with
    /// the emoji.
    pub async fn create_emoji(&self, guild: &str, name: &str, image: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/emojis");
        let body = json!({"name": name, "image": image});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Renames a custom emoji, as Emoji's name field does.
    pub async fn rename_emoji(&self, guild: &str, emoji: &str, name: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/emojis/{emoji}");
        let body = json!({ "name": name });
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    pub async fn delete_emoji(&self, guild: &str, emoji: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/emojis/{emoji}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Discord's default sticker packs, as its own client offers them:
    /// every account has them, so it takes no permission.
    pub async fn sticker_packs(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/sticker-packs")).await
    }

    /// A server's stickers, each with who uploaded it.
    pub async fn guild_stickers(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/stickers");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Uploads a sticker as Discord's client does: a form with `name`,
    /// `tags`, `description` and the file, in that order. Discord answers
    /// with the sticker.
    pub async fn create_sticker(
        &self,
        guild: &str,
        fields: [(&str, &str); 3],
        file: (&str, &str, &[u8]),
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/stickers");
        let (content_type, body) = form(&fields, file);
        self.json(
            self.request(Method::POST, &path)
                .header(header::CONTENT_TYPE, content_type)
                .body(body),
        )
        .await
    }

    /// Changes a sticker's name, related emoji and description; its file
    /// stays.
    pub async fn edit_sticker(&self, guild: &str, sticker: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/stickers/{sticker}");
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    pub async fn delete_sticker(&self, guild: &str, sticker: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/stickers/{sticker}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Pauses a server's invites or DMs until a time, or resumes them, as
    /// Security Actions does: `body` has `invites_disabled_until`,
    /// `dms_disabled_until` and `lockdown_duration_hours`. Discord answers
    /// with the server's `incidents_data`, and GUILD_UPDATE.
    pub async fn incident_actions(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/incident-actions");
        self.json(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// Whether a server's moderators need two-factor authentication, 1, or
    /// not, 0; only its owner may, with two-factor authentication on.
    /// Discord answers with `{level}`.
    pub async fn set_mfa_level(&self, guild: &str, level: u8) -> Result<Value> {
        let path = format!("/guilds/{guild}/mfa");
        self.json(with_json(
            self.request(Method::POST, &path),
            &json!({ "level": level }),
        ))
        .await
    }

    /// Deletes a server, as only its owner may.
    pub async fn delete_guild(&self, guild: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/delete");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Gives a server to `owner`, with the code emailed for it, or none
    /// when two-factor authentication confirms it instead.
    pub async fn transfer_guild(&self, guild: &str, owner: &str, code: Option<&str>) -> Result<()> {
        let path = format!("/guilds/{guild}");
        self.empty(with_json(
            self.request(Method::PATCH, &path),
            &json!({ "owner_id": owner, "code": code }),
        ))
        .await
    }

    /// Has Discord email the owner a code to give the server away.
    pub async fn send_guild_pincode(&self, guild: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/pincode");
        self.empty(self.request(Method::PUT, &path)).await
    }

    /// How many members hold each role, by role id.
    pub async fn role_member_counts(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/member-counts");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a role with `body`'s fields; it takes Manage Roles. Discord
    /// answers with the role, and GUILD_ROLE_CREATE.
    pub async fn create_role(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Role, None, body);
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes a role with `body`'s fields. Discord answers with the role,
    /// and GUILD_ROLE_UPDATE.
    pub async fn modify_role(&self, guild: &str, role: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Role, Some(role), body);
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Moves roles, `[{"id", "position"}, ...]`. Discord answers with every
    /// role, and GUILD_ROLE_UPDATE for each moved.
    pub async fn move_roles(&self, guild: &str, positions: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles");
        self.json(with_json(self.request(Method::PATCH, &path), positions))
            .await
    }

    /// Deletes a role, and GUILD_ROLE_DELETE follows.
    pub async fn delete_role(&self, guild: &str, role: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/roles/{role}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The ids of up to 100 members holding a role.
    pub async fn role_member_ids(&self, guild: &str, role: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/member-ids");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A role's Linked Roles requirements, as its Links tab reads them:
    /// groups of requirements, any group of which a member meets in full.
    pub async fn role_connections(&self, guild: &str, role: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/connections/configuration");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Sets a role's Linked Roles requirements, all of them; an empty list
    /// clears them, as the Links tab's Clear all does.
    pub async fn set_role_connections(
        &self,
        guild: &str,
        role: &str,
        groups: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/connections/configuration");
        self.json(with_json(self.request(Method::PUT, &path), groups))
            .await
    }

    /// Gives a role to these members at once, as Add Members does.
    pub async fn add_role_members(
        &self,
        guild: &str,
        role: &str,
        members: &[String],
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/roles/{role}/members");
        let body = json!({ "member_ids": members });
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Changes this account's user: its display name and avatar, as
    /// Discord's profile editor sends them. Discord answers with the user,
    /// and USER_UPDATE.
    pub async fn modify_me(&self, body: &Value) -> Result<Value> {
        self.json(with_json(self.request(Method::PATCH, "/users/@me"), body))
            .await
    }

    /// Changes this account's main profile: its bio, pronouns, banner and
    /// banner colour. Discord answers with the profile, and USER_UPDATE.
    pub async fn modify_profile_me(&self, body: &Value) -> Result<Value> {
        self.json(with_json(
            self.request(Method::PATCH, "/users/@me/profile"),
            body,
        ))
        .await
    }

    /// Chooses the server whose tag this account wears, or none, as Discord's
    /// profile editor saves it. USER_UPDATE follows.
    pub async fn set_server_tag(&self, server: Option<&str>) -> Result<()> {
        let body = serde_json::json!({
            "identity_guild_id": server,
            "identity_enabled": server.is_some(),
        });
        self.empty(with_json(
            self.request(Method::PUT, "/users/@me/clan"),
            &body,
        ))
        .await
    }

    /// Changes a member's voice state, as the voice menu does: `mute` and
    /// `deaf` for the server's, and `channel_id` to move them, which with
    /// null disconnects them. Discord answers with the member, and
    /// VOICE_STATE_UPDATE.
    pub async fn modify_member_voice(&self, guild: &str, user: &str, body: &Value) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}");
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// Gives a member a role, or with `add` false takes it away.
    pub async fn member_role(&self, guild: &str, user: &str, role: &str, add: bool) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}/roles/{role}");
        let method = if add { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Times a member out until `until`, an ISO 8601 time at most 28 days
    /// away, or with none ends their timeout.
    pub async fn time_out(
        &self,
        guild: &str,
        user: &str,
        until: Option<&str>,
        reason: &str,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}");
        let body = json!({"communication_disabled_until": until});
        let request = with_json(self.request(Method::PATCH, &path), &body);
        self.empty(audit_reason(request, reason)).await
    }

    /// Removes a member from a server; they may join again with an invite.
    pub async fn kick(&self, guild: &str, user: &str, reason: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/members/{user}");
        self.empty(audit_reason(self.request(Method::DELETE, &path), reason))
            .await
    }

    /// Bans a member, deleting what they wrote in the last `delete_seconds`,
    /// up to a week.
    pub async fn ban(
        &self,
        guild: &str,
        user: &str,
        delete_seconds: u32,
        reason: &str,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/bans/{user}");
        let body = json!({"delete_message_seconds": delete_seconds.min(MAX_BAN_DELETE)});
        let request = with_json(self.request(Method::PUT, &path), &body);
        self.empty(audit_reason(request, reason)).await
    }

    /// A server's webhooks, as Integrations' Webhooks lists them; takes
    /// Manage Webhooks.
    pub async fn guild_webhooks(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/webhooks");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A channel's webhooks, as Integrations in its settings lists them;
    /// takes Manage Webhooks there.
    pub async fn channel_webhooks(&self, channel: &str) -> Result<Value> {
        let path = format!("/channels/{channel}/webhooks");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a webhook posting in a channel, as New Webhook does.
    pub async fn create_webhook(&self, channel: &str, name: &str) -> Result<Value> {
        let path = format!("/channels/{channel}/webhooks");
        self.json(with_json(
            self.request(Method::POST, &path),
            &json!({"name": name}),
        ))
        .await
    }

    /// Changes a webhook's name, its channel and its `avatar` (a data URI,
    /// or null for the default): those given, the rest staying as they are.
    pub async fn edit_webhook(
        &self,
        webhook: &str,
        name: Option<&str>,
        channel: Option<&str>,
        avatar: Option<&Value>,
    ) -> Result<Value> {
        let path = format!("/webhooks/{webhook}");
        let mut body = json!({});
        if let Some(name) = name {
            body["name"] = json!(name);
        }
        if let Some(channel) = channel {
            body["channel_id"] = json!(channel);
        }
        if let Some(avatar) = avatar {
            body["avatar"] = avatar.clone();
        }
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    pub async fn delete_webhook(&self, webhook: &str) -> Result<()> {
        let path = format!("/webhooks/{webhook}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// A server's integrations, as Integrations' Bots and Apps lists them;
    /// takes Manage Server.
    pub async fn guild_integrations(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/integrations");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Removes an integration from a server, as Remove App does: Discord
    /// kicks its bot and deletes its webhooks. Takes Manage Server.
    pub async fn delete_integration(&self, guild: &str, integration: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/integrations/{integration}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The permissions an app's commands have in a server, one entry for
    /// each command with any and one for the app's own: `[{id, application_id,
    /// guild_id, permissions: [{id, type, permission}]}]`.
    pub async fn command_permissions(&self, app: &str, guild: &str) -> Result<Value> {
        let path = format!("/applications/{app}/guilds/{guild}/commands/permissions");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Replaces who may use a command, or all of the app's (`command` is
    /// the app's id), in a server. It takes Manage Server and Manage Roles.
    pub async fn edit_command_permissions(
        &self,
        app: &str,
        guild: &str,
        command: &str,
        permissions: &[(String, u8, bool)],
    ) -> Result<()> {
        let path = format!("/applications/{app}/guilds/{guild}/commands/{command}/permissions");
        let permissions: Vec<Value> = permissions
            .iter()
            .map(|(id, kind, allowed)| json!({"id": id, "type": kind, "permission": allowed}))
            .collect();
        let body = json!({"permissions": permissions});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Up to 100 of a server's applications to join with a status,
    /// `SUBMITTED`, `APPROVED` or `REJECTED`, as Review Applications
    /// lists them: `{guild_join_requests, total}`.
    pub async fn join_requests(&self, guild: &str, status: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/requests?status={status}&limit=100");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Approves or rejects an application to join, `action` `APPROVED` or
    /// `REJECTED`.
    pub async fn act_on_join_request(
        &self,
        guild: &str,
        request: &str,
        action: &str,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/requests/id/{request}");
        self.json(with_json(
            self.request(Method::PATCH, &path),
            &json!({"action": action}),
        ))
        .await
    }

    /// A server's soundboard sounds, as its settings' Soundboard lists
    /// them: `{items: [sound]}`.
    pub async fn guild_sounds(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/soundboard-sounds");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Adds a sound, `body` holding its `name`, `sound` (a data URI),
    /// `volume` and emoji; or changes one, without `sound`.
    pub async fn save_guild_sound(
        &self,
        guild: &str,
        sound: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let request = match sound {
            Some(sound) => self.request(
                Method::PATCH,
                &format!("/guilds/{guild}/soundboard-sounds/{sound}"),
            ),
            None => self.request(Method::POST, &format!("/guilds/{guild}/soundboard-sounds")),
        };
        self.json(with_json(request, body)).await
    }

    pub async fn delete_guild_sound(&self, guild: &str, sound: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/soundboard-sounds/{sound}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// How many members a prune would kick: those not seen for `days`
    /// holding no role but `roles`.
    pub async fn prune_count(&self, guild: &str, days: u8, roles: &[String]) -> Result<Value> {
        let mut path = format!("/guilds/{guild}/prune?days={days}");
        for role in roles {
            let _ = write!(path, "&include_roles={}", encode(role));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// Kicks the members a prune counts, as Prune Members does, waiting
    /// for Discord's count of them.
    pub async fn prune(&self, guild: &str, days: u8, roles: &[String]) -> Result<Value> {
        let path = format!("/guilds/{guild}/prune");
        let body = json!({"days": days, "compute_prune_count": true, "include_roles": roles});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Bans several members at once, as Members' selection does, deleting
    /// what they wrote in the last `delete_seconds`: Discord answers with
    /// `banned_users` and `failed_users`, and refuses when it bans none.
    pub async fn bulk_ban(
        &self,
        guild: &str,
        users: &[String],
        delete_seconds: u32,
        reason: &str,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/bulk-ban");
        let body = json!({
            "user_ids": users,
            "delete_message_seconds": delete_seconds.min(MAX_BAN_DELETE),
        });
        let request = with_json(self.request(Method::POST, &path), &body);
        self.json(audit_reason(request, reason)).await
    }

    /// Makes an invite to a server's channel that lasts `max_age` seconds,
    /// 0 for good, and works `max_uses` times, 0 for any number, as
    /// Discord's invite dialog asks, `temporary` granting only temporary
    /// membership, and `guest` only a visit to a voice channel (Discord's
    /// `IS_GUEST_INVITE` flag); its code.
    pub async fn create_invite(
        &self,
        channel: &str,
        max_age: u32,
        max_uses: u32,
        temporary: bool,
        guest: bool,
    ) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let mut body = json!({"max_age": max_age, "max_uses": max_uses, "temporary": temporary});
        if guest {
            body["flags"] = json!(GUEST_INVITE);
        }
        self.invite(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Makes an invite to an Activity in a server's voice channel, as
    /// Discord's "Invite friends to" an Activity does: an invite of
    /// `target_type` 2, an embedded application, naming the application
    /// by `target_application_id`; it lasts `max_age` seconds and works
    /// `max_uses` times as [`Self::create_invite`]'s; its code.
    pub async fn create_activity_invite(
        &self,
        channel: &str,
        application: &str,
        max_age: u32,
        max_uses: u32,
    ) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let body = json!({
            "max_age": max_age,
            "max_uses": max_uses,
            "target_type": EMBEDDED_APPLICATION,
            "target_application_id": application,
        });
        self.invite(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Makes an invite to a server's channel for one person, as Discord's
    /// Invite to Server does: it works once and lasts Discord's default of
    /// a day, and `unique` asks for a new one rather than a similar one
    /// reused; its code.
    pub async fn create_invite_once(&self, channel: &str) -> Result<String> {
        let path = format!("/channels/{channel}/invites");
        let body = json!({"max_uses": 1, "unique": true});
        let request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", context("User Invite Context Menu"));
        self.invite(request).await
    }

    /// The code of the invite a request made.
    async fn invite(&self, request: RequestBuilder) -> Result<String> {
        let response = self.execute(request).await?;
        // Discord answers 204, with nothing, when the server paused invites.
        if response.status() == StatusCode::NO_CONTENT {
            bail!("This server has paused invites.");
        }
        let invite: Value = serde_json::from_slice(
            &response
                .bytes()
                .await
                .context("could not read Discord's answer")?,
        )
        .context("could not understand Discord's answer")?;
        invite["code"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("Discord made no invite."))
    }

    /// An invite, as Discord's client asks before joining by it: with the
    /// server's member and online counts, when it expires and what joining
    /// would let this account do. `typed` is what someone typed into Join a
    /// Server, which the client sends along.
    pub async fn resolve_invite(&self, code: &str, typed: Option<&str>) -> Result<Value> {
        let mut path = format!(
            "/invites/{}?with_counts=true&with_expiration=true&with_permissions=true",
            encode(code)
        );
        if let Some(typed) = typed {
            let _ = write!(path, "&inputValue={}", encode(typed));
        }
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's scheduled event, with how many people are interested
    /// in it, as Discord's client asks before showing it.
    pub async fn scheduled_event(&self, guild: &str, event: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}?with_user_count=true");
        self.json(self.request(Method::GET, &path)).await
    }

    /// This account's scheduled-event subscriptions in a server.
    pub async fn own_scheduled_events(&self, guild: &str) -> Result<Value> {
        let path = format!("/users/@me/scheduled-events?guild_ids={guild}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Marks this account interested in a server's scheduled event, or
    /// no longer interested in it.
    pub async fn set_scheduled_event_interest(
        &self,
        guild: &str,
        event: &str,
        interested: bool,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/users/@me");
        let request = if interested {
            with_json(
                self.request(Method::PUT, &path),
                &json!({ "response": scheduled_event::INTERESTED }),
            )
        } else {
            self.request(Method::DELETE, &path)
        };
        self.empty(request).await
    }

    /// Answers for one occurrence of a recurring event, by its id
    /// ([`scheduled_event::occurrence_id`]): interested in it, not
    /// interested in it, or no answer of its own (none), following the
    /// series again.
    pub async fn set_scheduled_event_occurrence(
        &self,
        guild: &str,
        event: &str,
        occurrence: &str,
        interested: Option<bool>,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/{occurrence}/users/@me");
        let request = match interested {
            Some(interested) => with_json(
                self.request(Method::PUT, &path),
                &json!({ "response": if interested {
                    scheduled_event::INTERESTED
                } else {
                    scheduled_event::UNINTERESTED
                } }),
            ),
            None => self.request(Method::DELETE, &path),
        };
        self.empty(request).await
    }

    /// A server's scheduled and active events, with how many are
    /// interested in each, as Discord's client asks when its Events
    /// dialog opens.
    pub async fn scheduled_events(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/scheduled-events?with_user_count=true");
        self.json(self.request(Method::GET, &path)).await
    }

    /// The first hundred people interested in an event, with their
    /// server profiles, for Who's interested.
    pub async fn scheduled_event_users(&self, guild: &str, event: &str) -> Result<Value> {
        let path =
            format!("/guilds/{guild}/scheduled-events/{event}/users?limit=100&with_member=true");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a scheduled event, or changes the one `event` names, with
    /// `body` as [`scheduled_event::EventForm::body`] or a status
    /// change gives it.
    pub async fn save_scheduled_event(
        &self,
        guild: &str,
        event: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let request = match event {
            Some(event) => self.request(
                Method::PATCH,
                &format!("/guilds/{guild}/scheduled-events/{event}"),
            ),
            None => self.request(Method::POST, &format!("/guilds/{guild}/scheduled-events")),
        };
        self.json(with_json(request, body)).await
    }

    /// Changes or skips one occurrence of a recurring event, with `body`
    /// as [`scheduled_event::exception_body`] gives it.
    pub async fn save_scheduled_event_exception(
        &self,
        guild: &str,
        event: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/exceptions");
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Puts one occurrence of a recurring event back as its series has it,
    /// by its exception id.
    pub async fn delete_scheduled_event_exception(
        &self,
        guild: &str,
        event: &str,
        exception: &str,
    ) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}/exceptions/{exception}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Deletes a scheduled event.
    pub async fn delete_scheduled_event(&self, guild: &str, event: &str) -> Result<()> {
        let path = format!("/guilds/{guild}/scheduled-events/{event}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Makes a server, with `body` as
    /// [`crate::guild_template::create_body`] gives it.
    pub async fn create_guild(&self, body: &Value) -> Result<Value> {
        self.json(with_json(self.request(Method::POST, "/guilds"), body))
            .await
    }

    /// A server template, by its code.
    pub async fn guild_template(&self, code: &str) -> Result<Value> {
        let path = format!("/guilds/templates/{}", encode(code));
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a server from a template.
    pub async fn create_guild_from_template(&self, code: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/templates/{}", encode(code));
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// A gift code, with the subscription plan it grants, as Discord's
    /// client asks for a gift link in a message: without the SKU's
    /// application, which BACKCORD doesn't show.
    pub async fn gift_code(&self, code: &str) -> Result<Value> {
        let path = format!(
            "/entitlements/gift-codes/{}?with_application=false&with_subscription_plan=true",
            encode(code)
        );
        self.json(self.request(Method::GET, &path)).await
    }

    /// Redeems a gift code for this account, in the channel its link was
    /// opened in when it was one, as Discord's client sends it without a
    /// payment source; the entitlement it grants.
    pub async fn redeem_gift_code(&self, code: &str, channel: Option<&str>) -> Result<Value> {
        let path = format!("/entitlements/gift-codes/{}/redeem", encode(code));
        let body = json!({"channel_id": channel, "gateway_checkout_context": null});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// What authorizing an application would do, as Discord's client asks
    /// before showing it; `query` is [`crate::oauth::Request::preview_query`].
    pub async fn oauth_preview(&self, query: &str) -> Result<Value> {
        let path = format!("/oauth2/authorize?{query}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Authorizes an application, with the query
    /// [`crate::oauth::Request::authorize_query`] makes, in the server
    /// `guild` when it installs to one, with a bot's `permissions`; the
    /// answer says where Discord sends the person next.
    pub async fn authorize_oauth(
        &self,
        query: &str,
        user_install: bool,
        guild: Option<&str>,
        permissions: Option<u64>,
    ) -> Result<Value> {
        let path = format!("/oauth2/authorize?{query}");
        let body = json!({
            "authorize": true,
            "integration_type": u64::from(user_install),
            "guild_id": guild,
            "permissions": permissions.map(|bits| bits.to_string()),
        });
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// This account's friend invites (`type` 2), as Add Friend lists them.
    pub async fn friend_invites(&self) -> Result<Value> {
        self.json(self.request(Method::GET, "/users/@me/invites"))
            .await
    }

    /// Makes a friend invite: a link anyone opens to become this account's
    /// friend, for a week and a few uses, as Discord gives it.
    pub async fn create_friend_invite(&self) -> Result<Value> {
        self.json(with_json(
            self.request(Method::POST, "/users/@me/invites"),
            &json!({}),
        ))
        .await
    }

    /// Revokes every friend invite of this account.
    pub async fn revoke_friend_invites(&self) -> Result<()> {
        self.json_or_null(self.request(Method::DELETE, "/users/@me/invites"))
            .await
            .map(drop)
    }

    /// Joins a server by an invite, from this gateway `session`, as
    /// Discord's client does; `context` says where, as
    /// [`crate::invite::Preview::context`] makes it. Discord may ask for a
    /// [`Captcha`] first, whose solution goes with the next try.
    pub async fn accept_invite(
        &self,
        code: &str,
        session: &str,
        context: &Value,
        solved: Option<(&Captcha, &str)>,
    ) -> Result<Value> {
        let path = format!("/invites/{}", encode(code));
        let body = json!({"session_id": session});
        let mut request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", encoded_context(context));
        if let Some((captcha, solution)) = solved {
            for (name, value) in captcha.headers(solution) {
                request = request.header(name, value);
            }
        }
        self.json_unless_solved(request, solved.is_some()).await
    }

    /// A channel object, as `GET /channels/{id}` gives it.
    pub async fn channel(&self, channel: &str) -> Result<Value> {
        let path = format!("/channels/{channel}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's channels and categories, as channel objects.
    pub async fn guild_channels(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/channels");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a channel or category in a server from `body`, a channel
    /// object's fields; the new channel object. Discord sends CHANNEL_CREATE.
    pub async fn create_channel(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/channels");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Channel, None, body);
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes a channel's or category's fields that `body` names; Discord
    /// sends CHANNEL_UPDATE.
    pub async fn edit_channel(&self, channel: &str, body: &Value) -> Result<()> {
        let path = format!("/channels/{channel}");
        let body =
            &*crate::localedit::real_out(crate::localedit::Kind::Channel, Some(channel), body);
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
            .map(drop)
    }

    /// The voice regions a server's voice channels may be set to:
    /// `[{"id", "name", "optimal", "deprecated", "custom"}, ...]`.
    pub async fn guild_regions(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/regions");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Moves a server's channels and categories, `[{"id", "position",
    /// "parent_id", "lock_permissions"}, ...]`, the last two optional;
    /// Discord sends CHANNEL_UPDATE for each that changed.
    pub async fn move_channels(&self, guild: &str, moves: &Value) -> Result<()> {
        let path = format!("/guilds/{guild}/channels");
        self.empty(with_json(self.request(Method::PATCH, &path), moves))
            .await
    }

    /// Deletes a server's channel or category for good; Discord sends
    /// CHANNEL_DELETE, and moves a category's channels out of it.
    pub async fn delete_channel(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}");
        self.json(self.request(Method::DELETE, &path))
            .await
            .map(drop)
    }

    /// Sets a voice channel's status, the line under its name; none clears
    /// it. Discord sends VOICE_CHANNEL_STATUS_UPDATE.
    pub async fn set_voice_status(&self, channel: &str, status: Option<&str>) -> Result<()> {
        let path = format!("/channels/{channel}/voice-status");
        self.empty(with_json(
            self.request(Method::PUT, &path),
            &json!({"status": status}),
        ))
        .await
    }

    /// Sets a role's or member's overwrite in a channel or category, as
    /// Channel Permissions saves each one; Discord sends CHANNEL_UPDATE.
    pub async fn put_overwrite(&self, channel: &str, id: &str, body: &Value) -> Result<()> {
        let path = format!("/channels/{channel}/permissions/{id}");
        self.empty(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// Takes a role's or member's overwrite off a channel or category;
    /// Discord sends CHANNEL_UPDATE.
    pub async fn delete_overwrite(&self, channel: &str, id: &str) -> Result<()> {
        let path = format!("/channels/{channel}/permissions/{id}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Leaves a server, as a member rather than one lurking in it.
    pub async fn leave_guild(&self, guild: &str) -> Result<()> {
        let path = format!("/users/@me/guilds/{guild}");
        self.empty(with_json(
            self.request(Method::DELETE, &path),
            &json!({"lurking": false}),
        ))
        .await
    }

    /// Whether this account may ring the others in a DM, beyond calling them.
    pub async fn ringable(&self, channel: &str) -> Result<bool> {
        let path = format!("/channels/{channel}/call");
        let answer = self.json(self.request(Method::GET, &path)).await?;
        Ok(answer["ringable"].as_bool().unwrap_or(false))
    }

    /// Rings everyone in a DM or group DM call who isn't in it yet.
    pub async fn ring(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/call/ring");
        let body = json!({"recipients": null});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Rings `recipients` alone for a DM or group DM call, as Discord's
    /// client does for someone added to a group while its call goes on.
    pub async fn ring_people(&self, channel: &str, recipients: &[String]) -> Result<()> {
        let path = format!("/channels/{channel}/call/ring");
        let body = json!({ "recipients": recipients });
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Stops ringing this account for a call, which declines it.
    pub async fn stop_ringing(&self, channel: &str, me: &str) -> Result<()> {
        let path = format!("/channels/{channel}/call/stop-ringing");
        let body = json!({"recipients": [me]});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Shows `thumbnail`, a JPEG as a data URI, as the preview of this
    /// account's live stream, as Discord's client does every few minutes.
    pub async fn stream_preview(&self, stream_key: &str, thumbnail: &str) -> Result<()> {
        let path = format!("/streams/{stream_key}/preview");
        let body = json!({"thumbnail": thumbnail});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Tells this account's friends in the stream's server, those who want
    /// stream notifications, that it went live, as Discord's client does when
    /// "Notify my friends in the server" is ticked. Only the streamer, and only
    /// in a server.
    pub async fn notify_stream(&self, stream_key: &str) -> Result<()> {
        let path = format!("/streams/{stream_key}/notify");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// The address of someone's live stream's preview, as Discord's client
    /// asks for it beside their profile: `{url}`; none before the first.
    pub async fn stream_preview_url(&self, stream_key: &str) -> Result<Option<String>> {
        let version = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        let path = format!("/streams/{stream_key}/preview?version={version}");
        let answer = self.json(self.request(Method::GET, &path)).await?;
        Ok(answer["url"].as_str().map(String::from))
    }

    /// Discord's own soundboard sounds, which every account may play.
    pub async fn default_soundboard_sounds(&self) -> Result<Vec<crate::soundboard::Sound>> {
        let sounds = self
            .json(self.request(Method::GET, "/soundboard-default-sounds"))
            .await?;
        Ok(crate::soundboard::parse_all(&sounds))
    }

    /// The server `guild`'s most played sounds, by id, the best ranked
    /// first; see [`crate::soundboard::parse_top`].
    pub async fn top_soundboard_sounds(&self, guild: &str) -> Result<Vec<String>> {
        let path = format!("/guilds/{guild}/top-soundboard-sounds");
        let top = self.json(self.request(Method::GET, &path)).await?;
        Ok(crate::soundboard::parse_top(&top))
    }

    /// Plays `sound` in the call `channel`, as Discord's client does: with
    /// its emoji, and its server unless it's one of Discord's own. Discord
    /// sends everyone there VOICE_CHANNEL_EFFECT_SEND, and plays nothing
    /// itself.
    pub async fn send_soundboard_sound(
        &self,
        channel: &str,
        sound: &crate::soundboard::Sound,
    ) -> Result<()> {
        let path = format!("/channels/{channel}/send-soundboard-sound");
        let mut body = json!({
            "sound_id": sound.id,
            "emoji_id": sound.emoji_id,
            "emoji_name": sound.emoji_name,
        });
        if let Some(guild) = &sound.guild {
            body["source_guild_id"] = json!(guild);
        }
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Plays this account's join sound, which its settings name, for the
    /// call `channel` it just joined, with one of Discord's emoji
    /// animations, as Discord's client does: premium animations 10 to 15.
    pub async fn custom_call_sound(&self, channel: &str, animation: u32) -> Result<()> {
        let path = format!("/channels/{channel}/custom-call-sounds");
        let body = json!({"animation_type": 0, "animation_id": animation});
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Sends an emoji to everyone in the call `channel`, which this account
    /// is in, unmuted by the server and undeafened: Discord sends them
    /// VOICE_CHANNEL_EFFECT_SEND. `animation_type` is 0 for Nitro's, whose
    /// `animation_id` picks one of 0 to 20, or 1 for the standard one.
    pub async fn voice_channel_effect(
        &self,
        channel: &str,
        emoji_id: Option<&str>,
        emoji_name: &str,
        animation_type: u32,
        animation_id: u32,
    ) -> Result<()> {
        let path = format!("/channels/{channel}/voice-channel-effects");
        let body = json!({
            "emoji_id": emoji_id,
            "emoji_name": emoji_name,
            "animation_type": animation_type,
            "animation_id": animation_id,
        });
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Downloads a file from Discord's CDN or media proxy, or the test
    /// server, refusing anything over `limit` bytes. It waits its turn among
    /// [`DOWNLOADS`].
    pub async fn download(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        allowed(url)?;
        let _turn = self.downloads.acquire().await?;
        self.read_file(url, limit).await
    }

    /// Downloads a file as [`Self::download`] does, handing `coming` all
    /// that came of it so far as each part arrives, so a moving picture's
    /// first frame can show before the rest is in, and how long the whole
    /// is when the server told.
    pub async fn download_coming(
        &self,
        url: &str,
        limit: usize,
        coming: &mut (dyn FnMut(&[u8], Option<u64>) + Send),
    ) -> Result<Vec<u8>> {
        allowed(url)?;
        let _turn = self.downloads.acquire().await?;
        self.read_file_coming(url, limit, coming).await
    }

    /// Downloads a file as [`Self::download`] does, without waiting for a
    /// turn: one someone opened, such as the image the viewer shows, which
    /// shouldn't wait behind the previews and avatars a channel asks for.
    pub async fn download_now(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        allowed(url)?;
        self.read_file(url, limit).await
    }

    /// Downloads one of the files Discord's web client loads from
    /// `discord.com/assets/`, such as its sounds, by its name there (letters,
    /// digits and one dot), or from the test server's `/assets/`. Refuses a
    /// file over `limit` bytes.
    pub async fn client_asset(&self, name: &str, limit: usize) -> Result<Vec<u8>> {
        if name.is_empty()
            || name.matches('.').count() != 1
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        {
            bail!("not one of Discord's client files");
        }
        let base = client::test_server().unwrap_or("https://discord.com");
        self.read_file(&format!("{base}/assets/{name}"), limit)
            .await
    }

    /// Downloads a file without checking where it is from.
    /// A file over `limit` is refused as soon as its size is told, not once
    /// that much of it came.
    async fn read_file(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        self.read_file_coming(url, limit, &mut |_: &[u8], _: Option<u64>| {})
            .await
    }

    /// [`Self::read_file`], handing `coming` what came so far with each
    /// part, and the length told. A connection that breaks on the way goes on
    /// from where it was once: a preview has tries of its own after that.
    async fn read_file_coming(
        &self,
        url: &str,
        limit: usize,
        coming: &mut (dyn FnMut(&[u8], Option<u64>) + Send),
    ) -> Result<Vec<u8>> {
        let mut response = self.get_file(url).await?;
        let mut told = response.content_length();
        if told.is_some_and(|size| size > limit as u64) {
            return Err(TooLarge.into());
        }
        let version = version(response.headers());
        let mut breaks = 0;
        let mut data = Vec::with_capacity(told.map_or(0, |size| size as usize));
        loop {
            let error = match self.next_chunk(&mut response).await {
                Ok(Some(chunk)) => {
                    data.extend_from_slice(&chunk);
                    if data.len() > limit {
                        return Err(TooLarge.into());
                    }
                    coming(&data, told);
                    continue;
                }
                Ok(None) => return Ok(data),
                Err(error) => error,
            };
            let size = data.len() as u64;
            let goes_on;
            (response, goes_on) = self
                .rest(url, version.as_ref(), size, &mut breaks, 1, error)
                .await?;
            if !goes_on {
                data.clear();
                told = response.content_length();
                if told.is_some_and(|size| size > limit as u64) {
                    return Err(TooLarge.into());
                }
            }
        }
    }

    /// Downloads a file from Discord's CDN or media proxy into `file` as it
    /// arrives, as [`Self::download`] does, returning its size. A connection
    /// that breaks on the way goes on from where it was ([`CONTINUES`]).
    pub async fn download_into(
        &self,
        url: &str,
        file: &mut std::fs::File,
        limit: u64,
    ) -> Result<u64> {
        allowed(url)?;
        self.fill(url, file, limit).await
    }

    async fn fill(&self, url: &str, file: &mut std::fs::File, limit: u64) -> Result<u64> {
        use std::io::{Seek, Write};
        let mut response = self.get_file(url).await?;
        if response.content_length().is_some_and(|size| size > limit) {
            return Err(TooLarge.into());
        }
        let mut version = version(response.headers());
        let mut size = 0u64;
        // The breaks since the file last got further by a good part, and how
        // far that was: one that starts over and breaks there again got no
        // further, or it would start over for good.
        let mut breaks = 0;
        let mut since = 0u64;
        loop {
            let error = match self.next_chunk(&mut response).await {
                Ok(Some(chunk)) => {
                    size += chunk.len() as u64;
                    if size > limit {
                        return Err(TooLarge.into());
                    }
                    file.write_all(&chunk).context("could not keep the file")?;
                    continue;
                }
                Ok(None) => break,
                Err(error) => error,
            };
            if size >= since + FURTHER {
                breaks = 0;
            }
            since = size.max(since);
            let goes_on;
            (response, goes_on) = self
                .rest(url, version.as_ref(), size, &mut breaks, CONTINUES, error)
                .await?;
            if !goes_on {
                file.set_len(0)
                    .and_then(|()| file.rewind())
                    .context("could not keep the file")?;
                size = 0;
                version = self::version(response.headers());
            }
        }
        file.flush().context("could not keep the file")?;
        Ok(size)
    }

    /// Asks for the rest of the file at `url`, of `version`, after it broke
    /// off with `error` past `size` bytes, while asking may still work: until
    /// it broke `most` times, which `breaks` counts. Whether the answer goes
    /// on from there; else it's the whole of it, as the file changed or no
    /// ranges are taken.
    async fn rest(
        &self,
        url: &str,
        version: Option<&header::HeaderValue>,
        size: u64,
        breaks: &mut u32,
        most: u32,
        mut error: anyhow::Error,
    ) -> Result<(Response, bool)> {
        let response = loop {
            let Some(version) = version.filter(|_| *breaks < most) else {
                return Err(error);
            };
            tokio::time::sleep(CONTINUE_WAIT * 2u32.pow(*breaks)).await;
            *breaks += 1;
            tracing::debug!(%error, size, "a download broke off, going on from there");
            let request = self
                .files(url)?
                .get(url)
                .header(header::RANGE, format!("bytes={size}-"))
                .header(header::IF_RANGE, version);
            match self.send_file(request).await {
                Ok(response) => break response,
                // Discord's own refusal, a 429 too, isn't asked again.
                Err(refused) if refused.is::<Refused>() => return Err(refused),
                Err(again) if may_work_later(&again) => error = again,
                Err(other) => return Err(other),
            }
        };
        if response.status() != StatusCode::PARTIAL_CONTENT {
            return Ok((response, false));
        }
        let start = response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|value| content_range(value.to_str().ok()?));
        if start.is_none_or(|(start, _)| start != size) {
            bail!("Discord sent another part of the file than the one asked for");
        }
        Ok((response, true))
    }

    /// Asks for an attachment's link signed anew, once its signature ran out.
    pub async fn renew_attachment(&self, url: &str) -> Result<String> {
        let renewed = self.renew_attachments(&[url.to_owned()]).await?;
        let (_, renewed) = renewed
            .into_iter()
            .next()
            .context("Discord gave no new link")?;
        Ok(renewed)
    }

    /// Asks for several attachments' links signed anew in one request, 50 at
    /// most: each with its new one, those Discord gives.
    pub async fn renew_attachments(&self, urls: &[String]) -> Result<Vec<(String, String)>> {
        let body = json!({ "attachment_urls": urls });
        let request = self.request(Method::POST, "/attachments/refresh-urls");
        let answer = self.json(with_json(request, &body)).await?;
        Ok(answer["refreshed_urls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|link| {
                let renewed = link["refreshed"].as_str()?;
                allowed(renewed).ok()?;
                Some((link["original"].as_str()?.to_owned(), renewed.to_owned()))
            })
            .collect())
    }

    /// Asks Discord's CDN or media proxy for a file's bytes from `from`, up
    /// to `to` when given, as a browser asks for the part of a video it
    /// plays: an HTTP Range request. A server that doesn't take ranges sends
    /// the whole file, which [`FilePart::start`] tells. Refuses a file over
    /// `limit` bytes.
    pub async fn download_part(
        &self,
        url: &str,
        from: u64,
        to: Option<u64>,
        limit: u64,
    ) -> Result<
        FilePart<
            impl futures_util::Stream<Item = Result<impl std::ops::Deref<Target = [u8]> + Send + use<>>>
            + Send
            + Unpin
            + use<>,
        >,
    > {
        allowed(url)?;
        let range = match to {
            Some(to) => format!("bytes={from}-{}", to.saturating_sub(1)),
            None => format!("bytes={from}-"),
        };
        let response = self
            .send_file(self.files(url)?.get(url).header(header::RANGE, range))
            .await?;
        let (start, size) = if response.status() == StatusCode::PARTIAL_CONTENT {
            response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|value| content_range(value.to_str().ok()?))
                .context("Discord sent part of the file without saying which")?
        } else {
            (0, response.content_length())
        };
        if size.is_some_and(|size| size > limit) {
            return Err(TooLarge.into());
        }
        let stall = self.stall;
        let chunks =
            futures_util::stream::unfold(Some((response, start)), move |state| async move {
                let (mut response, at) = state?;
                match tokio::time::timeout(stall, response.chunk()).await {
                    Err(_) => Some((Err(Stalled.into()), None)),
                    Ok(Err(error)) => Some((
                        Err(anyhow::Error::new(error).context("the download stopped")),
                        None,
                    )),
                    Ok(Ok(None)) => None,
                    Ok(Ok(Some(chunk))) => {
                        let at = at + chunk.len() as u64;
                        if at > limit {
                            return Some((Err(TooLarge.into()), None));
                        }
                        Some((Ok(chunk), Some((response, at))))
                    }
                }
            });
        Ok(FilePart {
            start,
            size,
            chunks: Box::pin(chunks),
        })
    }

    /// Asks for a file, giving up if Discord doesn't answer within [`STALL`].
    async fn get_file(&self, url: &str) -> Result<Response> {
        self.send_file(self.files(url)?.get(url)).await
    }

    /// The client the file at `url` is asked for with.
    fn files(&self, url: &str) -> Result<Client> {
        if crate::message::unlocked_media(url) && !known(url) {
            outside(url).cloned()
        } else {
            Ok(self.http.now())
        }
    }

    /// Sends a request for a file as [`Self::get_file`] does.
    /// Files come as they are, never compressed on the way as the API's
    /// answers are: their size and byte ranges are the file's own, which
    /// limits and resumed downloads count on, and pictures and videos are
    /// compressed already.
    async fn send_file(&self, request: RequestBuilder) -> Result<Response> {
        let (client, request) = request
            .header(header::ACCEPT_ENCODING, "identity")
            .build_split();
        let request = request.context("could not build the request")?;
        if !crate::firewall::check(
            Some(request.method().as_str()),
            request.url(),
            "Discord files",
        ) {
            bail!(crate::firewall::BLOCKED);
        }
        let response = tokio::time::timeout(self.stall, client.execute(request))
            .await
            .map_err(|_| Stalled)?
            .context("could not reach Discord")?;
        if !response.status().is_success() {
            return Err(Refused(response.status()).into());
        }
        Ok(response)
    }

    /// The next part of a file, or none at its end. Discord sending nothing
    /// for [`STALL`] ends the download.
    async fn next_chunk(
        &self,
        response: &mut Response,
    ) -> Result<Option<impl std::ops::Deref<Target = [u8]>>> {
        tokio::time::timeout(self.stall, response.chunk())
            .await
            .map_err(|_| Stalled)?
            .context("the download stopped")
    }

    /// [`Self::json`], never sent again after a 429: a sign-in's request
    /// may carry a captcha's solution, which Discord takes once, so the
    /// person hears how long to wait instead.
    async fn json_once(&self, request: RequestBuilder) -> Result<Value> {
        let response = self.send_request(request, false).await?;
        let body = noted_bytes(response, self.stall)
            .await
            .context("could not read Discord's answer")?;
        serde_json::from_slice(&body).context("could not understand Discord's answer")
    }

    pub(crate) async fn json(&self, request: RequestBuilder) -> Result<Value> {
        let response = self.execute(request).await?;
        let body = noted_bytes(response, self.stall)
            .await
            .context("could not read Discord's answer")?;
        serde_json::from_slice(&body).context("could not understand Discord's answer")
    }

    async fn empty(&self, request: RequestBuilder) -> Result<()> {
        self.execute(request).await.map(drop)
    }

    /// [`Self::json`] for a route that may answer 204 with nothing, read as
    /// `null`.
    async fn json_or_null(&self, request: RequestBuilder) -> Result<Value> {
        let response = self.execute(request).await?;
        let body = noted_bytes(response, self.stall)
            .await
            .context("could not read Discord's answer")?;
        if body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&body).context("could not understand Discord's answer")
    }

    /// [`Self::json_or_null`], sent again after a 429 only when no captcha's
    /// solution goes with it (`solved`): Discord takes a solution once.
    async fn json_unless_solved(&self, request: RequestBuilder, solved: bool) -> Result<Value> {
        let response = self.send_request(request, !solved).await?;
        let body = noted_bytes(response, self.stall)
            .await
            .context("could not read Discord's answer")?;
        if body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&body).context("could not understand Discord's answer")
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
                Err(Stopped::Refused(wait)) => bail!(
                    "Discord refused too many of BACKCORD's requests lately, so BACKCORD stopped asking. Try again in {} min.",
                    wait.as_secs().div_ceil(60)
                ),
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
            let sending = client.execute(request);
            let response = if method == Method::GET {
                tokio::time::timeout(self.silence, sending).await
            } else {
                // Discord may be doing it still: its answer is waited for.
                Ok(sending.await)
            };
            let response = match response {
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
                self.limits.update(&route, response.headers());
                if !check {
                    return Ok(response);
                }
                return checked(response, self.stall).await;
            }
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

/// What asking for the games Discord detects found.
pub(crate) enum GameList {
    /// The list is as the version asked with.
    Unchanged,
    /// A new list went to the file, with its version.
    Written(Option<String>),
}

/// Turns Discord's refusals into errors a person can act on.
async fn checked(response: Response, stall: std::time::Duration) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    Err(refusal(status, &body(response, stall).await))
}

/// An answer's bytes, noted for Devtools with the request they answer:
/// refusals too, which are when the body matters most. One that stops for
/// `stall` gives up: HTTP/1.1, as through some proxies, has no ping to tell
/// that its connection died, and a channel then loaded until BACKCORD closed.
async fn noted_bytes(mut response: Response, stall: std::time::Duration) -> Result<bytes::Bytes> {
    let noted = response
        .extensions()
        .get::<crate::devtools::RequestId>()
        .copied();
    let mut parts = Vec::new();
    while let Some(part) = tokio::time::timeout(stall, response.chunk())
        .await
        .map_err(|_| Silent)??
    {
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

/// Whether `error` is Discord's lasting answer about what was asked (a 4xx
/// such as an unknown invite or a channel it can't read), not a passing one
/// (no connection, a 5xx, a 429's wait) that asking again later may change.
pub fn lasting_refusal(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<Refused>()
            .is_some_and(|Refused(status)| {
                status.is_client_error() && *status != StatusCode::TOO_MANY_REQUESTS
            })
    })
}

/// Whether Discord won't let this account have what was asked (403).
pub fn forbidden(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<Refused>()
            .is_some_and(|Refused(status)| *status == StatusCode::FORBIDDEN)
    })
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

/// A refusal with this status and body, as an error a person can act on.
fn refusal(status: StatusCode, body: &Value) -> anyhow::Error {
    // Discord's own words go in the error's chain, for logs: `{:#}` shows them.
    // The status stays at its root, for callers to tell refusals apart.
    let detail = anyhow::Error::new(Refused(status));
    let detail = match (body["code"].as_u64(), body["message"].as_str()) {
        (Some(code), Some(message)) => detail.context(DiscordError {
            code,
            message: message.to_owned(),
        }),
        _ => detail,
    };
    // How long a 429 asks to wait, for a caller that waits it out: on top,
    // as it says more to a person than a rate limit's code.
    if status == StatusCode::TOO_MANY_REQUESTS {
        let seconds = body["retry_after"].as_f64().unwrap_or(1.0);
        return detail.context(SlowDown(limits::sent_seconds(
            seconds,
            std::time::Duration::from_secs(1),
            std::time::Duration::from_secs(24 * 3600),
        )));
    }
    // A login or password Discord doesn't know, by its form error's code,
    // whatever language its words are in.
    let invalid = ["login", "password"].iter().any(|field| {
        body["errors"][field]["_errors"]
            .as_array()
            .is_some_and(|errors| errors.iter().any(|error| error["code"] == "INVALID_LOGIN"))
    });
    if invalid {
        return detail.context(InvalidLogin);
    }
    // A suspended account's sign-in answers with the token for its appeal.
    if status == StatusCode::FORBIDDEN
        && let Some(token) = body["suspended_user_token"].as_str()
    {
        return detail.context(Suspended {
            token: token.to_owned(),
        });
    }
    // An account its owner disabled or scheduled for deletion, which the
    // sign-in can restore.
    if let Some(code @ (ACCOUNT_SCHEDULED_FOR_DELETION | ACCOUNT_DISABLED)) = body["code"].as_u64()
    {
        return detail.context(AccountDisabled {
            scheduled: code == ACCOUNT_SCHEDULED_FOR_DELETION,
        });
    }
    // A login from a new location: by email, a form error on the login;
    // by phone, code 70007.
    let by_email = body["errors"]["login"]["_errors"]
        .as_array()
        .is_some_and(|errors| {
            errors
                .iter()
                .any(|error| error["code"] == "ACCOUNT_LOGIN_VERIFICATION_EMAIL")
        });
    if by_email || body["code"] == PHONE_VERIFICATION {
        return detail.context(LoginVerification { phone: !by_email });
    }
    // A request held back for two-factor authentication carries its ticket.
    if status == StatusCode::UNAUTHORIZED
        && body["code"] == mfa::MFA_REQUIRED
        && let Some(required) = mfa::Required::from_body(body)
    {
        return detail.context(required);
    }
    detail.context(match (status, body["code"].as_u64()) {
        (_, Some(UNKNOWN_USERNAME)) => anyhow!("Discord has nobody by that username."),
        (_, Some(REQUESTS_CLOSED)) => {
            anyhow!("They don't take friend requests from people they don't know.")
        }
        (_, Some(ALREADY_FRIENDS)) => anyhow!("You're already friends."),
        (_, Some(UNKNOWN_APPLICATION)) => anyhow!("Discord doesn't know that application."),
        (_, Some(UNKNOWN_INVITE | INVALID_INVITE)) => anyhow!(crate::invite::GONE),
        (StatusCode::NOT_FOUND, Some(INVALID_REMOTE_AUTH_TICKET)) => {
            anyhow!("Discord rejected the QR sign-in ticket. Try again with a new code.")
        }
        (_, Some(BANNED)) => anyhow!("You're banned from this server."),
        (_, Some(OWNS_SERVERS)) => anyhow!(
            "In order to delete or disable your account you must first transfer ownership of all servers that you own."
        ),
        (_, Some(TOO_MANY_SERVERS)) => {
            anyhow!("You're in as many servers as Discord allows. Leave one to join another.")
        }
        (_, Some(TOO_MANY_PINS)) => {
            anyhow!("This channel has as many pinned messages as Discord allows. Unpin one first.")
        }
        (_, Some(SERVER_FULL)) => anyhow!(crate::invite::FULL),
        (_, Some(INVITES_PAUSED)) => anyhow!("This server has paused invites."),
        (_, Some(UNKNOWN_GIFT)) => anyhow!("This gift code is invalid or has expired."),
        (_, Some(GIFT_EXHAUSTED)) => anyhow!("This gift has already been redeemed."),
        (_, Some(GIFT_OWNED)) => anyhow!("You already have what this gift grants."),
        (_, Some(GIFT_SELF)) => anyhow!("You can't redeem a gift you made."),
        (_, Some(GIFT_SUBSCRIPTION_MANAGED)) => anyhow!(
            "You subscribe to Nitro through another provider, such as an app store, so you can't redeem Nitro gifts."
        ),
        (_, Some(GIFT_SUBSCRIPTION_INCOMPATIBLE)) => {
            anyhow!("You can't redeem this gift while you're subscribed to Nitro.")
        }
        (_, Some(GIFT_INVOICE_OPEN)) => {
            anyhow!("You can't redeem this gift while your subscription has an open invoice.")
        }
        (_, Some(GIFT_FRAUD_REJECTED)) => anyhow!("Discord won't let this account use this gift."),
        (_, Some(UNKNOWN_EVENT)) => anyhow!("This event doesn't exist."),
        (_, Some(FORWARD_UNREADABLE)) => {
            anyhow!("You can't forward a message whose content you can't read.")
        }
        (_, Some(mfa::INVALID_MFA)) => anyhow!("That didn't work. Check it and try again."),
        (_, Some(mfa::MFA_REQUIRED)) => {
            anyhow!("Discord asks for two-factor authentication, which BACKCORD can't do here.")
        }
        (_, Some(MISSING_PERMISSIONS)) => {
            anyhow!("You don't have permission to do that in this server.")
        }
        (StatusCode::BAD_REQUEST, Some(INVALID_FORM_BODY))
            if let Some(errors) = form_errors(body) =>
        {
            anyhow!(errors)
        }
        // Only a 401 without a code of its own is about the login.
        (StatusCode::UNAUTHORIZED, Some(code)) if code != 0 => match body["message"].as_str() {
            Some(message) => anyhow!("Discord refused: {message}"),
            None => anyhow!("Discord answered {status}."),
        },
        _ => match status {
            StatusCode::UNAUTHORIZED => anyhow!(UNAUTHORIZED),
            StatusCode::FORBIDDEN => {
                anyhow!("Discord says you don't have permission to do that here.")
            }
            StatusCode::NOT_FOUND => anyhow!("Discord no longer has that message or channel."),
            StatusCode::PAYLOAD_TOO_LARGE => {
                anyhow!("Discord says the file is too large for your account.")
            }
            StatusCode::TOO_MANY_REQUESTS => {
                let wait = body["retry_after"].as_f64().unwrap_or(1.0).ceil();
                anyhow!("Discord asks BACKCORD to slow down. Try again in {wait} s.")
            }
            StatusCode::BAD_REQUEST if body["captcha_key"].is_array() => {
                let message = "Discord asked for a captcha. Do this in the Discord app for now.";
                // The captcha, for a caller that can show it.
                return match Captcha::from_body(body) {
                    Some(captcha) => anyhow::Error::new(captcha).context(message),
                    None => anyhow!(message),
                };
            }
            _ => match body["message"].as_str() {
                Some(message) => anyhow!("Discord refused: {message}"),
                None => anyhow!("Discord answered {status}."),
            },
        },
    })
}

/// What Discord found wrong in a form it refused (code 50035), field by
/// field, as "Name: Must be between 2 and 100 in length."; none when it
/// named no field.
fn form_errors(body: &Value) -> Option<String> {
    fn walk(value: &Value, field: &str, found: &mut Vec<String>) {
        let Some(object) = value.as_object() else {
            return;
        };
        if let Some(errors) = object.get("_errors").and_then(Value::as_array) {
            for error in errors {
                if let Some(message) = error["message"].as_str() {
                    found.push(match field {
                        "" => message.to_owned(),
                        field => format!("{field}: {message}"),
                    });
                }
            }
        }
        for (key, value) in object.iter().filter(|(key, _)| *key != "_errors") {
            // An index names the field around it: `traits.0.label` is a
            // trait's label.
            let field = if key.bytes().all(|byte| byte.is_ascii_digit()) {
                field.to_owned()
            } else {
                let mut words = key.replace('_', " ");
                if let Some(first) = words.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                words
            };
            walk(value, &field, found);
        }
    }
    let mut found = Vec::new();
    walk(&body["errors"], "", &mut found);
    (!found.is_empty()).then(|| found.join(" "))
}

/// Discord's error codes that BACKCORD words itself.
const REQUESTS_CLOSED: u64 = 80000;
const UNKNOWN_USERNAME: u64 = 80004;
/// A phone number's login, or reset, that wants the texted code first.
const PHONE_VERIFICATION: u64 = 70007;
const ALREADY_FRIENDS: u64 = 80007;
const UNKNOWN_APPLICATION: u64 = 10002;
const UNKNOWN_INVITE: u64 = 10006;
const INVALID_INVITE: u64 = 50020;
pub const INVALID_REMOTE_AUTH_TICKET: u64 = 20042;
const BANNED: u64 = 40007;
/// Discord's code for disabling or deleting an account that owns servers.
const OWNS_SERVERS: u64 = 40011;
const TOO_MANY_SERVERS: u64 = 30001;
const SERVER_FULL: u64 = 30019;
const UNKNOWN_GIFT: u64 = 10038;
const GIFT_EXHAUSTED: u64 = 50050;
const GIFT_OWNED: u64 = 50051;
const GIFT_SELF: u64 = 50054;
const GIFT_FRAUD_REJECTED: u64 = 50097;
const GIFT_SUBSCRIPTION_MANAGED: u64 = 100021;
const GIFT_SUBSCRIPTION_INCOMPATIBLE: u64 = 100023;
const GIFT_INVOICE_OPEN: u64 = 100024;
const INVITES_PAUSED: u64 = 40069;
const UNKNOWN_EVENT: u64 = 10070;
/// A channel with as many pinned messages as it takes.
const TOO_MANY_PINS: u64 = 30003;
/// Forwarding a message whose content this account can't read.
const FORWARD_UNREADABLE: u64 = 160014;
const MISSING_PERMISSIONS: u64 = 50013;
const INVALID_FORM_BODY: u64 = 50035;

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

/// A new message's body as Discord's client sends it, before attachments
/// and a reply. With `enforce_nonce`, one sent again because its answer was
/// lost isn't posted twice: Discord gives back the one it has.
fn message_body(content: &str, nonce: &str) -> Value {
    json!({
        "mobile_network_type": "unknown",
        "content": content,
        "nonce": nonce,
        "enforce_nonce": true,
        "tts": false,
        "flags": 0,
    })
}

/// Uploaded files as a message's `attachments` name them.
fn attachments(uploads: &[Upload]) -> Value {
    uploads
        .iter()
        .enumerate()
        .map(|(index, upload)| {
            let mut attachment = json!({
                "id": index.to_string(),
                "filename": upload.filename,
                "uploaded_filename": upload.uploaded_filename,
            });
            if let Some(description) = &upload.description {
                attachment["description"] = description.as_str().into();
            }
            if let Some(voice) = &upload.voice {
                attachment["duration_secs"] = voice.duration_secs.into();
                attachment["waveform"] = voice.waveform.as_str().into();
            }
            attachment
        })
        .collect()
}

/// A forum post as Discord's client asks for one: the thread, and its
/// first message nested in it, which carries no nonce.
fn post_body(
    title: &str,
    archive_after: u16,
    tags: &[String],
    content: &str,
    uploads: &[Upload],
) -> Value {
    let mut message = json!({ "content": content });
    if !uploads.is_empty() {
        message["attachments"] = attachments(uploads);
    }
    json!({
        "name": title,
        "auto_archive_duration": archive_after,
        "applied_tags": tags,
        "message": message,
    })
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

/// Percent-encodes a path segment.
/// The most of a banned member's messages a ban deletes: a week.
pub const MAX_BAN_DELETE: u32 = 7 * 24 * 3600;

/// Discord keeps up to 512 characters of an audit log's reason.
const MAX_REASON: usize = 512;

/// Gives a moderation request the reason the audit log shows, URL-encoded as
/// Discord reads it; none when it's empty.
fn audit_reason(request: RequestBuilder, reason: &str) -> RequestBuilder {
    let reason = reason.trim();
    if reason.is_empty() {
        return request;
    }
    let end = reason
        .char_indices()
        .nth(MAX_REASON)
        .map_or(reason.len(), |(end, _)| end);
    request.header("X-Audit-Log-Reason", encode(&reason[..end]))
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

/// Refuses a file from anywhere but where [`known`] says, or a site Unlock
/// Embeds shows a picture or video of ([`outside`]).
fn allowed(url: &str) -> Result<()> {
    if !known(url) && !crate::message::unlocked_media(url) {
        bail!("not a Discord file");
    }
    Ok(())
}

/// Whether `url` is on Discord's CDN or media proxy, one of the GIF
/// providers' or games' pictures, or the test server's.
fn known(url: &str) -> bool {
    let test_file = client::test_server()
        .and_then(|server| url.strip_prefix(server))
        .is_some_and(|path| path.starts_with('/'));
    test_file
        || discord_file(url)
        || crate::gifs::provider_media(url)
        || crate::activity::outside_picture(url)
        || crate::people_plus::picture_allowed(url)
        || crate::larp::picture_allowed(url)
        || crate::emojiplus_hosts::picture_allowed(url)
}

/// The client for a site a message names, which Unlock Embeds shows a
/// picture or video of: without Discord's cookies, and only to the internet
/// (`safe_fetch.rs`), as anyone who can write here chooses the address.
fn outside(url: &str) -> Result<&'static Client> {
    static CLIENT: std::sync::OnceLock<Option<Client>> = std::sync::OnceLock::new();
    let parsed = reqwest::Url::parse(url).context("not a web address")?;
    if !crate::safe_fetch::public_url(&parsed) {
        bail!(crate::safe_fetch::LOCAL);
    }
    CLIENT
        .get_or_init(|| {
            crate::safe_fetch::builder(5)
                .user_agent(client::user_agent())
                .connect_timeout(std::time::Duration::from_secs(15))
                .https_only(true)
                .build()
                .ok()
        })
        .as_ref()
        .context("could not set up HTTPS")
}

/// Whether `url` is on Discord's CDN or its media proxy, which serves
/// embeds' pictures from `images-ext-1.discordapp.net` and the like.
fn discord_file(url: &str) -> bool {
    let Some(host) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .map(|(host, _)| host)
    else {
        return false;
    };
    let proxy = host
        .strip_prefix("images-ext-")
        .and_then(|host| host.strip_suffix(".discordapp.net"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    proxy || host == "cdn.discordapp.com" || host == "media.discordapp.net"
}

/// The desktop app's version an update answer names: the manifest's host
/// version, as `[1, 0, 9271]`, or the old endpoint's `name`.
fn manifest_version(answer: &Value) -> Option<String> {
    let joined = |host: &Value| {
        let parts = host.as_array()?;
        let parts: Option<Vec<String>> = parts
            .iter()
            .map(|part| part.as_u64().map(|part| part.to_string()))
            .collect();
        Some(parts?.join("."))
    };
    if let Some(version) = joined(&answer["full"]["host_version"]) {
        return Some(version);
    }
    if let Some(modules) = answer["modules"].as_object()
        && let Some(version) = modules
            .values()
            .find_map(|module| joined(&module["full"]["host_version"]))
    {
        return Some(version);
    }
    answer["name"].as_str().map(str::to_owned)
}

/// The native build an update manifest names, its `metadata_version`: the
/// number Discord's updater gives the app as `native_build_number`.
fn manifest_native_build(answer: &Value) -> Option<u64> {
    answer["metadata_version"]
        .as_u64()
        .filter(|&number| number > 0)
}

#[cfg(test)]
mod desktop_version_tests {
    use super::*;

    #[test]
    fn reads_the_host_version_from_the_manifest() {
        let manifest =
            json!({"modules": {"discord_modules": {"full": {"host_version": [1, 0, 9271]}}}});
        assert_eq!(manifest_version(&manifest).as_deref(), Some("1.0.9271"));
        let top = json!({"full": {"host_version": [1, 0, 9300]}});
        assert_eq!(manifest_version(&top).as_deref(), Some("1.0.9300"));
        assert_eq!(
            manifest_version(&json!({"name": "1.0.172"})).as_deref(),
            Some("1.0.172")
        );
        assert_eq!(manifest_version(&json!({})), None);
    }

    #[test]
    fn reads_the_native_build_from_the_manifest() {
        let manifest = json!({"full": {"host_version": [1, 0, 9275]}, "metadata_version": 101988});
        assert_eq!(manifest_native_build(&manifest), Some(101988));
        // Asked without an install's id, the manifest names none.
        assert_eq!(
            manifest_native_build(&json!({"metadata_version": null})),
            None
        );
        assert_eq!(manifest_native_build(&json!({"metadata_version": 0})), None);
    }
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

    /// Only a request nothing answered is lost: one that found nobody to
    /// connect to for certain, one whose connection closed perhaps.
    #[tokio::test]
    async fn a_request_with_no_connection_is_lost_and_a_refused_one_isnt() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/a.png", listener.local_addr().unwrap());
        let api = super::Api::anonymous().unwrap();
        tokio::spawn(async move {
            // Hangs up on the first request.
            let (socket, _) = listener.accept().await.unwrap();
            drop(listener);
            drop(socket);
        });
        // A port held but never listened on: the listener's, once let go,
        // could be another test's by the second request.
        let held = tokio::net::TcpSocket::new_v4().unwrap();
        held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let nobody = format!("http://{}/a.png", held.local_addr().unwrap());
        let request = async |url: &str| {
            anyhow::Context::context(api.http.now().get(url).send().await, "Can't reach Discord.")
                .unwrap_err()
        };
        assert_eq!(super::lost(&request(&url).await), Some(super::Lost::Unsure));
        assert_eq!(
            super::lost(&request(&nobody).await),
            Some(super::Lost::Unreached)
        );
        let slow = super::SlowDown(std::time::Duration::from_secs(1));
        assert_eq!(super::lost(&anyhow::Error::new(slow)), None);
        assert_eq!(super::lost(&anyhow::anyhow!("Missing Permissions")), None);
        // While its files went, no message was posted.
        let stalled = super::unposted(anyhow::Error::new(super::Stalled).context("No storage."));
        assert_eq!(stalled.to_string(), "No storage.");
        assert_eq!(super::lost(&stalled), Some(super::Lost::Upload));
        let refused = super::unposted(anyhow::anyhow!("Too large."));
        assert_eq!(super::lost(&refused), None);
    }

    /// A storage that failed for a moment had the message fail with its
    /// files; one that refused them still does.
    #[tokio::test]
    async fn files_the_storage_failed_to_take_go_again() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (answer, lost) in [
            ("503 Service Unavailable", Some(super::Lost::Upload)),
            ("403 Forbidden", None),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let storage = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                // The whole file: a socket closed on bytes unread takes its
                // answer with it.
                let mut request = Vec::new();
                while !request.ends_with(b"hello") {
                    let got = socket.read_buf(&mut request).await.unwrap();
                    assert!(got > 0, "the file was cut short");
                }
                let answer = format!("HTTP/1.1 {answer}\r\ncontent-length: 0\r\n\r\n");
                socket.write_all(answer.as_bytes()).await.unwrap();
                std::future::pending::<()>().await;
            });
            let target = format!(
                r#"{{"attachments":[{{"upload_url":"{storage}/up","upload_filename":"a/b"}}]}}"#
            );
            let target: &'static str = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{target}",
                target.len()
            )
            .leak();
            let mut api = super::Api::anonymous().unwrap();
            api.base = breaks_off(vec![target]).await.0;
            let error = api
                .upload("1", "a.txt", b"hello".to_vec(), None)
                .await
                .map(drop)
                .map_err(super::unposted)
                .unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("Discord's file storage answered {answer}.")
            );
            assert_eq!(super::lost(&error), lost);
            // Of the message itself, Discord may have taken it.
            let message = super::refusal(super::StatusCode::BAD_GATEWAY, &super::Value::Null);
            assert_eq!(super::lost(&message), None);
        }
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
    fn a_poll_goes_as_discords_client_sends_it() {
        use super::{NewAnswer, NewPoll};
        let answer = |text: &str, emoji: Option<&str>| NewAnswer {
            text: text.into(),
            emoji: emoji.map(Into::into),
        };
        let poll = NewPoll {
            question: "Lunch?".into(),
            answers: vec![
                answer("Pizza", Some("🍕")),
                answer("Soup", Some("talk:77")),
                answer("Salad", None),
            ],
            hours: 24,
            multiselect: true,
        };
        assert_eq!(
            poll.body(),
            serde_json::json!({
                "question": {"text": "Lunch?"},
                "answers": [
                    {"poll_media": {"text": "Pizza", "emoji": {"name": "🍕"}}},
                    {"poll_media": {"text": "Soup", "emoji": {"id": "77", "name": ""}}},
                    {"poll_media": {"text": "Salad"}},
                ],
                "allow_multiselect": true,
                "duration": 24,
                "layout_type": 1,
            })
        );
    }

    #[test]
    fn a_files_description_goes_beside_its_upload() {
        let upload = super::Upload {
            filename: "cat.png".into(),
            uploaded_filename: "uploads/1/cat.png".into(),
            description: Some("A cat asleep".into()),
            voice: None,
        };
        assert_eq!(
            super::attachments(&[upload]),
            serde_json::json!([{ "id": "0", "filename": "cat.png",
                "uploaded_filename": "uploads/1/cat.png", "description": "A cat asleep" }])
        );
    }

    #[test]
    fn a_forum_post_nests_its_first_message() {
        let upload = super::Upload {
            filename: "crash.png".into(),
            uploaded_filename: "uploads/1/crash.png".into(),
            description: None,
            voice: None,
        };
        assert_eq!(
            super::post_body("Crash", 4320, &["7".into()], "It closes.", &[upload]),
            serde_json::json!({
                "name": "Crash",
                "auto_archive_duration": 4320,
                "applied_tags": ["7"],
                "message": {
                    "content": "It closes.",
                    "attachments": [
                        { "id": "0", "filename": "crash.png", "uploaded_filename": "uploads/1/crash.png" },
                    ],
                },
            })
        );
    }

    #[test]
    fn downloads_that_may_work_later() {
        use super::{Refused, StatusCode, may_work_later};
        let refused = |status| anyhow::Error::from(Refused(status));
        assert!(may_work_later(&refused(StatusCode::SERVICE_UNAVAILABLE)));
        assert!(may_work_later(&refused(StatusCode::TOO_MANY_REQUESTS)));
        assert!(!may_work_later(&refused(StatusCode::NOT_FOUND)));
        assert!(!may_work_later(&refused(StatusCode::FORBIDDEN)));
        assert!(!may_work_later(&anyhow::anyhow!("the file is too large")));
    }

    #[test]
    fn upload_limits_follow_nitro_and_boosts() {
        use super::{MIB, upload_limit};
        assert_eq!(upload_limit(0, None), 20 * MIB, "without Nitro");
        assert_eq!(upload_limit(3, None), 50 * MIB, "Nitro Basic");
        assert_eq!(upload_limit(2, None), 500 * MIB, "Nitro");
        assert_eq!(upload_limit(0, Some(1)), 20 * MIB, "level 1 adds nothing");
        assert_eq!(upload_limit(0, Some(2)), 50 * MIB);
        assert_eq!(upload_limit(0, Some(3)), 100 * MIB);
        assert_eq!(upload_limit(2, Some(3)), 500 * MIB, "the larger wins");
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

    #[tokio::test]
    async fn a_download_discord_stops_sending_gives_up() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        // The first answer stops partway through the file; the second never
        // comes. Both keep their connections open.
        tokio::spawn(async move {
            let mut held = vec![];
            for answer in [
                &b"HTTP/1.1 200 OK\r\ncontent-length: 8\r\n\r\nhalf"[..],
                b"",
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0; 1024]).await;
                socket.write_all(answer).await.unwrap();
                held.push(socket);
            }
            std::future::pending::<()>().await;
        });
        let mut api = super::Api::anonymous().unwrap();
        api.stall = std::time::Duration::from_millis(200);
        let url = format!("http://{address}/a.png");
        for _ in 0..2 {
            let error = api.read_file(&url, 1 << 10).await.unwrap_err();
            assert!(error.is::<super::Stalled>(), "{error:#}");
            assert!(super::may_work_later(&error));
        }
    }

    /// A server on this computer that gives `answers` in turn as they are,
    /// each on a connection it then closes; its address, and the requests it
    /// got once it gave them all.
    async fn breaks_off(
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

    /// A saved file whose connection broke started over from nothing.
    #[tokio::test]
    async fn a_download_that_breaks_off_goes_on_from_there() {
        let whole = "HTTP/1.1 200 OK\r\netag: \"a\"\r\ncontent-length: 8\r\n\r\nhalf";
        let rest = "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 4-7/8\r\ncontent-length: 4\r\n\r\nmore";
        let changed = "HTTP/1.1 200 OK\r\netag: \"b\"\r\ncontent-length: 3\r\n\r\nnew";
        let api = super::Api::anonymous().unwrap();
        for (second, kept) in [(rest, "halfmore"), (changed, "new")] {
            let (base, asked) = breaks_off(vec![whole, second]).await;
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("file");
            let mut file = std::fs::File::create(&path).unwrap();
            let size = api
                .fill(&format!("{base}/a.zip"), &mut file, 1 << 10)
                .await
                .unwrap();
            assert_eq!(size, kept.len() as u64);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), kept);
            let asked = asked.await.unwrap();
            assert!(!asked[0].contains("\r\nrange:"), "{}", asked[0]);
            assert!(asked[1].contains("\r\nrange: bytes=4-\r\n"), "{}", asked[1]);
            assert!(asked[1].contains("\r\nif-range: \"a\"\r\n"), "{}", asked[1]);
        }

        // Nothing tells whether the rest would be the same file's: it fails.
        let unknown = "HTTP/1.1 200 OK\r\ncontent-length: 8\r\n\r\nhalf";
        let (base, _asked) = breaks_off(vec![unknown]).await;
        let mut file = tempfile::tempfile().unwrap();
        let url = format!("{base}/a.zip");
        assert!(api.fill(&url, &mut file, 1 << 10).await.is_err());
    }

    /// Where no ranges are taken each answer is the whole file, and one that
    /// broke past its first MiB each time was downloaded again for good.
    #[tokio::test]
    async fn a_download_that_only_starts_over_gives_up() {
        let part = "a".repeat(super::FURTHER as usize + 1);
        let whole: &'static str = format!(
            "HTTP/1.1 200 OK\r\netag: \"a\"\r\ncontent-length: {}\r\n\r\n{part}",
            super::FURTHER * 2
        )
        .leak();
        // One more than it may ask for.
        let answers = vec![whole; super::CONTINUES as usize + 2];
        let api = super::Api::anonymous().unwrap();
        let (base, asked) = breaks_off(answers).await;
        let mut file = tempfile::tempfile().unwrap();
        let url = format!("{base}/a.zip");
        let filled = api.fill(&url, &mut file, super::FURTHER * 4).await;
        assert!(filled.is_err());
        assert!(!asked.is_finished(), "it was asked for again and again");
        asked.abort();
    }

    /// A preview whose connection broke near its end was downloaded again
    /// from nothing.
    #[tokio::test]
    async fn a_preview_that_breaks_off_goes_on_from_there_once() {
        let whole = "HTTP/1.1 200 OK\r\netag: \"a\"\r\ncontent-length: 8\r\n\r\nhalf";
        let rest = "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 4-7/8\r\ncontent-length: 4\r\n\r\nmore";
        let changed = "HTTP/1.1 200 OK\r\netag: \"b\"\r\ncontent-length: 3\r\n\r\nnew";
        let api = super::Api::anonymous().unwrap();
        for (second, kept, told) in [(rest, "halfmore", 8), (changed, "new", 3)] {
            let (base, asked) = breaks_off(vec![whole, second]).await;
            let mut last = (vec![], None);
            let mut coming = |came: &[u8], told: Option<u64>| last = (came.to_vec(), told);
            let data = api
                .read_file_coming(&format!("{base}/a.png"), 1 << 10, &mut coming)
                .await
                .unwrap();
            assert_eq!(data, kept.as_bytes());
            assert_eq!(last, (data, Some(told)));
            let asked = asked.await.unwrap();
            assert!(asked[1].contains("\r\nrange: bytes=4-\r\n"), "{}", asked[1]);
        }
        let short = "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 4-7/8\r\ncontent-length: 4\r\n\r\nmo";
        let (base, _asked) = breaks_off(vec![whole, short]).await;
        let error = api.read_file(&format!("{base}/a.png"), 1 << 10).await;
        assert!(super::may_work_later(&error.unwrap_err()));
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

    /// A message sent again after its answer was lost isn't posted twice.
    #[test]
    fn a_message_goes_with_its_nonce_enforced() {
        let body = super::message_body("hi", "7");
        assert_eq!(body["nonce"], "7");
        assert_eq!(body["enforce_nonce"], true);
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

    #[test]
    fn an_outside_picture_never_comes_from_this_network() {
        for home in [
            "https://127.0.0.1/a.png",
            "https://192.168.1.1/a.png",
            "https://localhost/a.png",
            "a.png",
        ] {
            assert!(super::outside(home).is_err(), "{home}");
        }
        assert!(super::outside("https://example.com/a.png").is_ok());
        assert!(super::known("https://cdn.discordapp.com/a/b.png"));
        assert!(!super::known("https://example.com/a.png"));
    }

    #[test]
    fn downloads_only_from_discord() {
        assert!(super::discord_file(
            "https://cdn.discordapp.com/attachments/1/2/a.png"
        ));
        assert!(super::discord_file(
            "https://images-ext-2.discordapp.net/external/x/https/example.com/a.png"
        ));
        assert!(!super::discord_file(
            "https://images-ext-.discordapp.net/a.png"
        ));
        assert!(!super::discord_file("https://example.com/a.png"));
        assert!(!super::discord_file(
            "https://cdn.discordapp.com.example.com/a.png"
        ));
    }

    #[test]
    fn refusals_carry_discords_code_and_say_what_went_wrong() {
        use super::{StatusCode, code, mfa, refusal};
        use serde_json::json;
        let form = json!({"code": 50035, "message": "Invalid Form Body", "errors": {
            "name": {"_errors": [{"code": "BASE_TYPE_BAD_LENGTH", "message": "Must be between 2 and 100 in length."}]},
            "traits": {"0": {"label": {"_errors": [{"message": "Too long."}]}}},
        }});
        let error = refusal(StatusCode::BAD_REQUEST, &form);
        assert_eq!(code(&error), Some(50035));
        assert_eq!(
            error.to_string(),
            "Name: Must be between 2 and 100 in length. Label: Too long."
        );

        let unreadable = json!({"code": 160014,
            "message": "You cannot forward a message whose content you cannot read"});
        assert_eq!(
            refusal(StatusCode::BAD_REQUEST, &unreadable).to_string(),
            "You can't forward a message whose content you can't read."
        );

        let pins = json!({"code": 30003, "message": "Maximum number of pins reached for the channel (50)"});
        assert_eq!(
            refusal(StatusCode::BAD_REQUEST, &pins).to_string(),
            "This channel has as many pinned messages as Discord allows. Unpin one first."
        );

        let denied = json!({"code": 50013, "message": "Missing Permissions"});
        let error = refusal(StatusCode::FORBIDDEN, &denied);
        assert_eq!(
            error.to_string(),
            "You don't have permission to do that in this server."
        );

        let held = json!({"code": 60003, "message": "Two factor is required for this operation",
            "mfa": {"ticket": "t", "methods": [{"type": "totp"}]}});
        let error = refusal(StatusCode::UNAUTHORIZED, &held);
        let required = error.downcast_ref::<mfa::Required>().unwrap();
        assert_eq!(required.methods, [mfa::Method::Totp]);
        assert_eq!(code(&error), Some(60003));

        // Only a 401 without a code is about the login.
        let other = json!({"code": 50001, "message": "Missing Access"});
        assert_eq!(
            refusal(StatusCode::UNAUTHORIZED, &other).to_string(),
            "Discord refused: Missing Access"
        );
        let login = json!({"code": 0, "message": "401: Unauthorized"});
        assert_eq!(
            refusal(StatusCode::UNAUTHORIZED, &login).to_string(),
            super::UNAUTHORIZED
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

    #[test]
    fn a_429_is_a_rate_limit_and_other_refusals_are_not() {
        use super::{Refused, StatusCode};
        assert!(Refused(StatusCode::TOO_MANY_REQUESTS).rate_limited());
        assert!(!Refused(StatusCode::NOT_FOUND).rate_limited());
        assert!(!Refused(StatusCode::FORBIDDEN).rate_limited());
        assert!(Refused(StatusCode::NOT_FOUND).gone());
        assert!(!Refused(StatusCode::TOO_MANY_REQUESTS).gone());
    }

    #[test]
    fn a_429_says_how_long_to_wait_and_other_refusals_do_not() {
        use super::{Refused, SlowDown, StatusCode, refusal, slow_down};
        use std::time::Duration;
        let limited = refusal(
            StatusCode::TOO_MANY_REQUESTS,
            &serde_json::json!({"retry_after": 2.5, "code": 20016, "message": "slowmode"}),
        );
        assert_eq!(slow_down(&limited), Some(Duration::from_millis(2500)));
        assert!(
            limited
                .downcast_ref::<Refused>()
                .is_some_and(Refused::rate_limited)
        );
        let refused = refusal(
            StatusCode::FORBIDDEN,
            &serde_json::json!({"code": 50013, "message": "Missing Permissions"}),
        );
        assert_eq!(slow_down(&refused), None);
        // A limit BACKCORD would wait on too long says so as before.
        let held = anyhow::Error::new(SlowDown(Duration::from_millis(61_200)));
        assert_eq!(slow_down(&held), Some(Duration::from_millis(61_200)));
        assert_eq!(
            held.to_string(),
            "Discord asks BACKCORD to slow down. Try again in 62 s."
        );
    }
}
