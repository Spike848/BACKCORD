//! Passkeys and security keys (WebAuthn), as Discord's web client uses them
//! on discord.com: Discord sends the request's options as a JSON string
//! (`{"publicKey": {"challenge": ..., "rpId": "discord.com",
//! "allowCredentials": [...]}}`), the authenticator signs the challenge, and
//! the answer goes back as the JSON of the `PublicKeyCredential`, its byte
//! fields in base64url (`PublicKeyCredential.toJSON()`). BACKCORD asks
//! Windows' own WebAuthn API (webauthn.dll), which shows Windows' dialog:
//! Windows Hello, a security key, or a phone. Elsewhere there's none to ask.
//!
//! See <https://docs.discord.food/authentication>: the two-factor step
//! (`POST /auth/mfa/webauthn`), the passwordless sign-in
//! (`POST /auth/passwordless/start`, `POST /auth/conditional/finish`),
//! a password reset's and a held-back request's confirmation.

use anyhow::{Context as _, Result};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};

/// The relying party Discord's passkeys belong to.
pub const RP_ID: &str = "discord.com";
/// The origin Discord's web client signs from.
pub const ORIGIN: &str = "https://discord.com";

/// How long Windows' dialog waits when Discord names no time: two minutes.
const TIMEOUT_MS: u32 = 120_000;

/// Whether this build can use a passkey: on Windows, through its WebAuthn
/// API.
pub const AVAILABLE: bool = cfg!(windows);

/// What Discord asks a passkey to sign, read from its options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub challenge: Vec<u8>,
    pub rp_id: String,
    /// The credentials Discord takes, by id; none for any passkey of the
    /// site's (a passwordless sign-in).
    pub allow: Vec<Vec<u8>>,
    pub timeout_ms: u32,
    /// `required`, `preferred` or `discouraged`.
    pub user_verification: String,
}

impl Request {
    /// Reads Discord's options: `{"publicKey": {...}}`, or the inner object.
    pub fn parse(options: &str) -> Result<Self> {
        let value: Value =
            serde_json::from_str(options).context("Discord's passkey request isn't readable.")?;
        let options = value.get("publicKey").unwrap_or(&value);
        let challenge = options["challenge"]
            .as_str()
            .and_then(decode)
            .context("Discord's passkey request has no challenge.")?;
        let allow = options["allowCredentials"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|credential| credential["id"].as_str().and_then(decode))
            .collect();
        Ok(Self {
            challenge,
            rp_id: options["rpId"].as_str().unwrap_or(RP_ID).to_owned(),
            allow,
            timeout_ms: options["timeout"]
                .as_u64()
                .and_then(|ms| u32::try_from(ms).ok())
                .filter(|ms| *ms > 0)
                .unwrap_or(TIMEOUT_MS),
            user_verification: options["userVerification"]
                .as_str()
                .unwrap_or("preferred")
                .to_owned(),
        })
    }

    /// The client data the authenticator signs a hash of, as a browser on
    /// discord.com writes it, in the specification's order.
    pub fn client_data_json(&self) -> String {
        format!(
            r#"{{"type":"webauthn.get","challenge":{},"origin":{},"crossOrigin":false}}"#,
            Value::from(URL_SAFE_NO_PAD.encode(&self.challenge)),
            Value::from(ORIGIN),
        )
    }
}

/// What the authenticator answered. Its signature is the answer itself:
/// nothing here is logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Assertion {
    pub credential_id: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub signature: Vec<u8>,
    pub user_handle: Option<Vec<u8>>,
    pub client_data_json: String,
}

impl std::fmt::Debug for Assertion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Assertion(..)")
    }
}

impl Assertion {
    /// The JSON of the `PublicKeyCredential`, as Discord takes it in
    /// `code`, `credential` or `data`.
    pub fn credential_json(&self) -> String {
        let id = URL_SAFE_NO_PAD.encode(&self.credential_id);
        json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "response": {
                "clientDataJSON": URL_SAFE_NO_PAD.encode(self.client_data_json.as_bytes()),
                "authenticatorData": URL_SAFE_NO_PAD.encode(&self.authenticator_data),
                "signature": URL_SAFE_NO_PAD.encode(&self.signature),
                "userHandle": self.user_handle.as_ref().map(|handle| URL_SAFE_NO_PAD.encode(handle)),
            },
            "clientExtensionResults": {},
        })
        .to_string()
    }
}

/// Bytes in base64url, padded or not; plain base64 is taken too.
fn decode(text: &str) -> Option<Vec<u8>> {
    let text: String = text
        .trim()
        .trim_end_matches('=')
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            other => other,
        })
        .collect();
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// Has Windows sign Discord's request (`options`, as Discord sent them)
/// with a passkey or security key, off the async threads, as Windows'
/// dialog waits for the person. The credential's JSON comes back. A
/// cancelled dialog, or no passkey for the account, is an error to show.
pub async fn sign(options: &str) -> Result<String> {
    let request = Request::parse(options)?;
    let assertion = tokio::task::spawn_blocking(move || platform::get_assertion(&request))
        .await
        .context("The passkey prompt stopped.")??;
    Ok(assertion.credential_json())
}

#[cfg(not(windows))]
mod platform {
    use super::{Assertion, Request, Result};

    pub(super) fn get_assertion(_request: &Request) -> Result<Assertion> {
        anyhow::bail!(
            "BACKCORD can use a passkey or security key only on Windows. Use another method."
        )
    }
}

#[cfg(windows)]
mod platform {
    use std::ptr::null_mut;

    use windows_sys::Win32::{
        Networking::WindowsWebServices::{
            WEBAUTHN_ASSERTION, WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
            WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS,
            WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS_VERSION_1, WEBAUTHN_CLIENT_DATA,
            WEBAUTHN_CLIENT_DATA_CURRENT_VERSION, WEBAUTHN_CREDENTIAL,
            WEBAUTHN_CREDENTIAL_CURRENT_VERSION, WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
            WEBAUTHN_CREDENTIALS, WEBAUTHN_HASH_ALGORITHM_SHA_256,
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED,
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED, WebAuthNAuthenticatorGetAssertion,
            WebAuthNFreeAssertion, WebAuthNGetErrorName,
        },
        UI::WindowsAndMessaging::GetForegroundWindow,
    };

    use super::{Assertion, Request, Result};

    /// Windows' code for a dialog the person closed.
    const NTE_USER_CANCELLED: i32 = 0x8009_0036_u32 as i32;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// The bytes `length` long at `data`, copied; none for a null pointer.
    ///
    /// # Safety
    /// `data` is null or points at `length` readable bytes.
    unsafe fn bytes(data: *const u8, length: u32) -> Vec<u8> {
        if data.is_null() || length == 0 {
            return Vec::new();
        }
        // SAFETY: the caller's promise.
        unsafe { std::slice::from_raw_parts(data, length as usize) }.to_vec()
    }

    /// The name Windows gives an error, such as `NotAllowedError`.
    fn error_name(code: i32) -> String {
        // SAFETY: WebAuthNGetErrorName takes any HRESULT and gives a static
        // string, or null.
        let name = unsafe { WebAuthNGetErrorName(code) };
        if name.is_null() {
            return String::new();
        }
        let mut length = 0;
        // SAFETY: the string ends with a zero.
        while unsafe { *name.add(length) } != 0 {
            length += 1;
        }
        // SAFETY: `length` characters are read up to the zero.
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, length) })
    }

    pub(super) fn get_assertion(request: &Request) -> Result<Assertion> {
        let client_data_json = request.client_data_json();
        let mut client_bytes = client_data_json.clone().into_bytes();
        let client_data = WEBAUTHN_CLIENT_DATA {
            dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
            cbClientDataJSON: u32::try_from(client_bytes.len())?,
            pbClientDataJSON: client_bytes.as_mut_ptr(),
            pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
        };
        let mut ids = request.allow.clone();
        let mut credentials = Vec::with_capacity(ids.len());
        for id in &mut ids {
            credentials.push(WEBAUTHN_CREDENTIAL {
                dwVersion: WEBAUTHN_CREDENTIAL_CURRENT_VERSION,
                cbId: u32::try_from(id.len())?,
                pbId: id.as_mut_ptr(),
                pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
            });
        }
        // SAFETY: the options are numbers and pointers, all of which may be
        // zero; version 1 reads only the fields set below.
        let mut options: WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS =
            unsafe { std::mem::zeroed() };
        options.dwVersion = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS_VERSION_1;
        options.dwTimeoutMilliseconds = request.timeout_ms;
        options.CredentialList = WEBAUTHN_CREDENTIALS {
            cCredentials: u32::try_from(credentials.len())?,
            pCredentials: if credentials.is_empty() {
                null_mut()
            } else {
                credentials.as_mut_ptr()
            },
        };
        options.dwAuthenticatorAttachment = WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY;
        options.dwUserVerificationRequirement = match request.user_verification.as_str() {
            "required" => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
            "discouraged" => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED,
            _ => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
        };
        let rp_id = wide(&request.rp_id);
        let mut answer: *mut WEBAUTHN_ASSERTION = null_mut();
        // SAFETY: every pointer points at memory alive until the call
        // returns; Windows' dialog goes over the window in front, BACKCORD's.
        let code = unsafe {
            WebAuthNAuthenticatorGetAssertion(
                GetForegroundWindow(),
                rp_id.as_ptr(),
                &client_data,
                &options,
                &mut answer,
            )
        };
        if code < 0 || answer.is_null() {
            let name = error_name(code);
            tracing::warn!(
                code = format!("{code:#010x}"),
                name,
                "Windows didn't use a passkey"
            );
            if code == NTE_USER_CANCELLED || name == "NotAllowedError" {
                anyhow::bail!(
                    "No passkey was used: the request was cancelled or timed out, or this device has no passkey for this account."
                );
            }
            anyhow::bail!("Windows couldn't use a passkey ({name}).");
        }
        // SAFETY: Windows answered with an assertion, read here and freed
        // once copied.
        let assertion = unsafe {
            let found = &*answer;
            let copied = Assertion {
                credential_id: bytes(found.Credential.pbId, found.Credential.cbId),
                authenticator_data: bytes(found.pbAuthenticatorData, found.cbAuthenticatorData),
                signature: bytes(found.pbSignature, found.cbSignature),
                user_handle: Some(bytes(found.pbUserId, found.cbUserId))
                    .filter(|handle| !handle.is_empty()),
                client_data_json,
            };
            WebAuthNFreeAssertion(answer);
            copied
        };
        Ok(assertion)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTIONS: &str = r#"{"publicKey":{"challenge":"ZmFrZS1jaGFsbGVuZ2U","timeout":60000,"rpId":"discord.com","allowCredentials":[{"type":"public-key","id":"a2V5LW9uZQ"}],"userVerification":"preferred"}}"#;

    #[test]
    fn discords_options_give_the_challenge_and_the_keys_it_takes() {
        let request = Request::parse(OPTIONS).unwrap();
        assert_eq!(request.challenge, b"fake-challenge");
        assert_eq!(request.rp_id, "discord.com");
        assert_eq!(request.allow, [b"key-one".to_vec()]);
        assert_eq!(request.timeout_ms, 60_000);
        // A passwordless sign-in's options name no key, nor a time.
        let any = Request::parse(r#"{"publicKey":{"challenge":"ZmFrZQ=="}}"#).unwrap();
        assert!(any.allow.is_empty());
        assert_eq!(any.timeout_ms, TIMEOUT_MS);
        assert!(Request::parse("{}").is_err());
        assert!(Request::parse("not json").is_err());
    }

    #[test]
    fn the_client_data_is_a_browsers_on_discord() {
        let request = Request::parse(OPTIONS).unwrap();
        assert_eq!(
            request.client_data_json(),
            r#"{"type":"webauthn.get","challenge":"ZmFrZS1jaGFsbGVuZ2U","origin":"https://discord.com","crossOrigin":false}"#
        );
    }

    #[test]
    fn the_credential_is_the_json_a_browser_gives() {
        let request = Request::parse(OPTIONS).unwrap();
        let assertion = Assertion {
            credential_id: b"key-one".to_vec(),
            authenticator_data: vec![1, 2, 3],
            signature: vec![0xff, 0xfe],
            user_handle: None,
            client_data_json: request.client_data_json(),
        };
        let credential: Value = serde_json::from_str(&assertion.credential_json()).unwrap();
        assert_eq!(credential["id"], "a2V5LW9uZQ");
        assert_eq!(credential["rawId"], credential["id"]);
        assert_eq!(credential["type"], "public-key");
        let response = &credential["response"];
        assert_eq!(response["authenticatorData"], "AQID");
        assert_eq!(response["signature"], "__4");
        assert!(response["userHandle"].is_null());
        let client = decode(response["clientDataJSON"].as_str().unwrap()).unwrap();
        assert_eq!(
            String::from_utf8(client).unwrap(),
            request.client_data_json()
        );
        // Nothing of it shows in a log line.
        assert_eq!(format!("{assertion:?}"), "Assertion(..)");
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn without_windows_a_passkey_says_so() {
        let error = sign(OPTIONS).await.unwrap_err();
        assert!(error.to_string().contains("only on Windows"), "{error}");
    }
}
