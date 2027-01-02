//! What Discord's refusals and a lost connection mean, in words the person can
//! act on.

use super::*;

/// Discord's codes for an account its owner disabled, or scheduled for
/// deletion.
const ACCOUNT_SCHEDULED_FOR_DELETION: u64 = 20011;
const ACCOUNT_DISABLED: u64 = 20013;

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

/// BACKCORD asks nothing for this long, as Discord refused too many of its
/// requests lately ([`crate::limits::Refusals`]). [`resting`] finds it in an
/// error's chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resting(pub std::time::Duration);

impl std::fmt::Display for Resting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Discord refused too many of BACKCORD's requests lately, so BACKCORD stopped asking. Try again in {} min.",
            self.0.as_secs().div_ceil(60)
        )
    }
}

impl std::error::Error for Resting {}

/// How long BACKCORD rests before a request it didn't send may go, if that's
/// why it failed.
pub fn resting(error: &anyhow::Error) -> Option<std::time::Duration> {
    error.downcast_ref::<Resting>().map(|resting| resting.0)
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
pub(super) struct Silent;

impl std::fmt::Display for Silent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Discord didn't answer")
    }
}

impl std::error::Error for Silent {}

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

/// Discord's code for a domain that doesn't show its proof.
const DOMAIN_UNPROVED: u64 = 50187;

/// A domain doesn't show that it's the account's: this is what to put on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unproved(pub String);

impl std::fmt::Display for Unproved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The domain doesn't show its proof.")
    }
}

impl std::error::Error for Unproved {}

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

/// Discord's code for a message naming an upload it doesn't have.
const UPLOADED_FILE_NOT_FOUND: u64 = 50146;

/// Whether Discord may have refused a message for the uploads it named, as
/// ones it let go of since, rather than for what it says: with fresh ones it
/// may go.
pub fn files_refused(error: &anyhow::Error) -> bool {
    !error.is::<Unposted>()
        && matches!(
            code(error),
            Some(UPLOADED_FILE_NOT_FOUND | INVALID_FORM_BODY)
        )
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
    // One too large to read was an answer: Discord took the request.
    let too_large = matches!(
        error.downcast_ref::<crate::file_fetch::Unread>(),
        Some(crate::file_fetch::Unread::TooLarge)
    );
    if error.is::<Silent>() || too_large {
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

/// A refusal with this status and body, as an error a person can act on.
pub(super) fn refusal(status: StatusCode, body: &Value) -> anyhow::Error {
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
    if body["code"] == DOMAIN_UNPROVED
        && let Some(proof) = body["proof"].as_str()
    {
        return detail.context(Unproved(proof.to_owned()));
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

#[cfg(test)]
mod tests {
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
