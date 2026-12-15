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
//!
//! A new passkey is made the same way, as Settings › Account security's
//! Register a Security Key does on discord.com: `POST
//! /users/@me/mfa/webauthn/credentials` with no body gives a ticket and the
//! creation options (`{"publicKey": {"rp": ..., "user": ...,
//! "pubKeyCredParams": [...], ...}}`), Windows makes the credential
//! ([`register`]), and the same endpoint with `name`, `ticket` and the
//! credential's JSON (its attestation object, `PublicKeyCredential.toJSON()`)
//! adds it. See <https://docs.discord.food/resources/user>.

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
        client_data("webauthn.get", &self.challenge)
    }
}

/// The client data of a `kind` of ceremony (`webauthn.get` or
/// `webauthn.create`) a browser on discord.com writes for `challenge`.
fn client_data(kind: &str, challenge: &[u8]) -> String {
    format!(
        r#"{{"type":{},"challenge":{},"origin":{},"crossOrigin":false}}"#,
        Value::from(kind),
        Value::from(URL_SAFE_NO_PAD.encode(challenge)),
        Value::from(ORIGIN),
    )
}

/// What Discord asks a new passkey to be made for, read from its creation
/// options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creation {
    pub challenge: Vec<u8>,
    pub rp_id: String,
    pub rp_name: String,
    /// The account's user handle, and the names the authenticator shows.
    pub user_id: Vec<u8>,
    pub user_name: String,
    pub user_display_name: String,
    /// The COSE algorithms Discord takes, in its order of preference.
    pub algorithms: Vec<i32>,
    /// The account's credentials already, which mustn't be made again.
    pub exclude: Vec<Vec<u8>>,
    pub timeout_ms: u32,
    /// `required`, `preferred` or `discouraged`.
    pub user_verification: String,
    /// Whether the passkey lives on the authenticator (a discoverable one):
    /// `required`, `preferred` or `discouraged`.
    pub resident_key: String,
    /// `platform` (Windows Hello), `cross-platform` (a key or a phone), or
    /// empty for either.
    pub attachment: String,
    /// `none`, `indirect`, `direct` or `enterprise`.
    pub attestation: String,
}

impl Creation {
    /// Reads Discord's creation options: `{"publicKey": {...}}`, or the
    /// inner object.
    pub fn parse(options: &str) -> Result<Self> {
        let value: Value = serde_json::from_str(options)
            .context("Discord's request for a new passkey isn't readable.")?;
        let options = value.get("publicKey").unwrap_or(&value);
        let challenge = options["challenge"]
            .as_str()
            .and_then(decode)
            .context("Discord's request for a new passkey has no challenge.")?;
        let user = &options["user"];
        let user_id = user["id"]
            .as_str()
            .and_then(decode)
            .context("Discord's request for a new passkey names no account.")?;
        let text = |value: &Value, default: &str| value.as_str().unwrap_or(default).to_owned();
        let mut algorithms: Vec<i32> = options["pubKeyCredParams"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|param| {
                param["type"]
                    .as_str()
                    .is_none_or(|kind| kind == "public-key")
            })
            .filter_map(|param| i32::try_from(param["alg"].as_i64()?).ok())
            .collect();
        if algorithms.is_empty() {
            // As the specification has a browser offer: ES256, then RS256.
            algorithms = vec![-7, -257];
        }
        let selection = &options["authenticatorSelection"];
        let resident_key = match selection["residentKey"].as_str() {
            Some(wanted) => wanted.to_owned(),
            None if selection["requireResidentKey"].as_bool() == Some(true) => "required".into(),
            None => "discouraged".into(),
        };
        Ok(Self {
            challenge,
            rp_id: options["rp"]["id"].as_str().unwrap_or(RP_ID).to_owned(),
            rp_name: text(&options["rp"]["name"], "Discord"),
            user_id,
            user_name: text(&user["name"], ""),
            user_display_name: user["displayName"]
                .as_str()
                .or_else(|| user["name"].as_str())
                .unwrap_or_default()
                .to_owned(),
            algorithms,
            exclude: options["excludeCredentials"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|credential| credential["id"].as_str().and_then(decode))
                .collect(),
            timeout_ms: options["timeout"]
                .as_u64()
                .and_then(|ms| u32::try_from(ms).ok())
                .filter(|ms| *ms > 0)
                .unwrap_or(TIMEOUT_MS),
            user_verification: text(&selection["userVerification"], "preferred"),
            resident_key,
            attachment: text(&selection["authenticatorAttachment"], ""),
            attestation: text(&options["attestation"], "none"),
        })
    }

    /// The client data the authenticator signs, as a browser on discord.com
    /// writes it for a new credential.
    pub fn client_data_json(&self) -> String {
        client_data("webauthn.create", &self.challenge)
    }
}

/// A credential the authenticator made. Nothing of it is logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Attestation {
    pub credential_id: Vec<u8>,
    /// The CBOR attestation object, with the credential's public key.
    pub attestation_object: Vec<u8>,
    pub client_data_json: String,
    /// How the authenticator was reached, as WebAuthn names transports.
    pub transports: Vec<&'static str>,
    /// `platform` or `cross-platform`, when known.
    pub attachment: Option<&'static str>,
}

impl std::fmt::Debug for Attestation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Attestation(..)")
    }
}

impl Attestation {
    /// The JSON of the new `PublicKeyCredential`, as Discord takes it in
    /// `credential`.
    pub fn credential_json(&self) -> String {
        let id = URL_SAFE_NO_PAD.encode(&self.credential_id);
        json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "authenticatorAttachment": self.attachment,
            "response": {
                "clientDataJSON": URL_SAFE_NO_PAD.encode(self.client_data_json.as_bytes()),
                "attestationObject": URL_SAFE_NO_PAD.encode(&self.attestation_object),
                "transports": self.transports,
            },
            "clientExtensionResults": {},
        })
        .to_string()
    }
}

/// Has Windows make a passkey or security key for Discord's creation
/// options, off the async threads, as Windows' dialog waits for the
/// person. The new credential's JSON comes back; a cancelled dialog is an
/// error to show.
pub async fn register(options: &str) -> Result<String> {
    let creation = Creation::parse(options)?;
    let attestation = tokio::task::spawn_blocking(move || platform::make_credential(&creation))
        .await
        .context("The passkey prompt stopped.")??;
    Ok(attestation.credential_json())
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
    use super::{Assertion, Attestation, Creation, Request, Result};

    pub(super) fn get_assertion(_request: &Request) -> Result<Assertion> {
        anyhow::bail!(
            "BACKCORD can use a passkey or security key only on Windows. Use another method."
        )
    }

    pub(super) fn make_credential(_creation: &Creation) -> Result<Attestation> {
        anyhow::bail!(
            "BACKCORD can add a passkey or security key only on Windows. Add one in Discord's web app."
        )
    }
}

#[cfg(windows)]
mod platform {
    use std::ptr::null_mut;

    use windows_sys::Win32::{
        Networking::WindowsWebServices::{
            WEBAUTHN_ASSERTION, WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_ANY,
            WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_DIRECT,
            WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_INDIRECT,
            WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE, WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
            WEBAUTHN_AUTHENTICATOR_ATTACHMENT_CROSS_PLATFORM,
            WEBAUTHN_AUTHENTICATOR_ATTACHMENT_PLATFORM,
            WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS,
            WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS_VERSION_1,
            WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS,
            WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS_VERSION_4, WEBAUTHN_CLIENT_DATA,
            WEBAUTHN_CLIENT_DATA_CURRENT_VERSION, WEBAUTHN_COSE_CREDENTIAL_PARAMETER,
            WEBAUTHN_COSE_CREDENTIAL_PARAMETER_CURRENT_VERSION,
            WEBAUTHN_COSE_CREDENTIAL_PARAMETERS, WEBAUTHN_CREDENTIAL,
            WEBAUTHN_CREDENTIAL_ATTESTATION, WEBAUTHN_CREDENTIAL_CURRENT_VERSION,
            WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY, WEBAUTHN_CREDENTIALS, WEBAUTHN_CTAP_TRANSPORT_BLE,
            WEBAUTHN_CTAP_TRANSPORT_HYBRID, WEBAUTHN_CTAP_TRANSPORT_INTERNAL,
            WEBAUTHN_CTAP_TRANSPORT_NFC, WEBAUTHN_CTAP_TRANSPORT_USB,
            WEBAUTHN_HASH_ALGORITHM_SHA_256, WEBAUTHN_RP_ENTITY_INFORMATION,
            WEBAUTHN_RP_ENTITY_INFORMATION_CURRENT_VERSION, WEBAUTHN_USER_ENTITY_INFORMATION,
            WEBAUTHN_USER_ENTITY_INFORMATION_CURRENT_VERSION,
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED,
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
            WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED, WebAuthNAuthenticatorGetAssertion,
            WebAuthNAuthenticatorMakeCredential, WebAuthNFreeAssertion,
            WebAuthNFreeCredentialAttestation, WebAuthNGetErrorName,
        },
        UI::WindowsAndMessaging::GetForegroundWindow,
    };

    use super::{Assertion, Attestation, Creation, Request, Result};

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

    /// The user verification Discord asks, as Windows takes it.
    fn verification(wanted: &str) -> u32 {
        match wanted {
            "required" => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
            "discouraged" => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_DISCOURAGED,
            _ => WEBAUTHN_USER_VERIFICATION_REQUIREMENT_PREFERRED,
        }
    }

    /// Why Windows made no credential, said as the person can act on it.
    fn refused(code: i32) -> anyhow::Error {
        let name = error_name(code);
        tracing::warn!(
            code = format!("{code:#010x}"),
            name,
            "Windows didn't make a passkey"
        );
        if code == NTE_USER_CANCELLED || name == "NotAllowedError" {
            return anyhow::anyhow!(
                "No passkey was added: the request was cancelled or timed out."
            );
        }
        if name == "InvalidStateError" {
            return anyhow::anyhow!("This passkey or security key is already on your account.");
        }
        anyhow::anyhow!("Windows couldn't make a passkey ({name}).")
    }

    pub(super) fn make_credential(creation: &Creation) -> Result<Attestation> {
        let client_data_json = creation.client_data_json();
        let mut client_bytes = client_data_json.clone().into_bytes();
        let client_data = WEBAUTHN_CLIENT_DATA {
            dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
            cbClientDataJSON: u32::try_from(client_bytes.len())?,
            pbClientDataJSON: client_bytes.as_mut_ptr(),
            pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
        };
        let (rp_id, rp_name) = (wide(&creation.rp_id), wide(&creation.rp_name));
        let rp = WEBAUTHN_RP_ENTITY_INFORMATION {
            dwVersion: WEBAUTHN_RP_ENTITY_INFORMATION_CURRENT_VERSION,
            pwszId: rp_id.as_ptr(),
            pwszName: rp_name.as_ptr(),
            pwszIcon: std::ptr::null(),
        };
        let mut user_id = creation.user_id.clone();
        let (user_name, display_name) =
            (wide(&creation.user_name), wide(&creation.user_display_name));
        let user = WEBAUTHN_USER_ENTITY_INFORMATION {
            dwVersion: WEBAUTHN_USER_ENTITY_INFORMATION_CURRENT_VERSION,
            cbId: u32::try_from(user_id.len())?,
            pbId: user_id.as_mut_ptr(),
            pwszName: user_name.as_ptr(),
            pwszIcon: std::ptr::null(),
            pwszDisplayName: display_name.as_ptr(),
        };
        let mut parameters: Vec<WEBAUTHN_COSE_CREDENTIAL_PARAMETER> = creation
            .algorithms
            .iter()
            .map(|algorithm| WEBAUTHN_COSE_CREDENTIAL_PARAMETER {
                dwVersion: WEBAUTHN_COSE_CREDENTIAL_PARAMETER_CURRENT_VERSION,
                pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
                lAlg: *algorithm,
            })
            .collect();
        let parameters = WEBAUTHN_COSE_CREDENTIAL_PARAMETERS {
            cCredentialParameters: u32::try_from(parameters.len())?,
            pCredentialParameters: parameters.as_mut_ptr(),
        };
        let mut ids = creation.exclude.clone();
        let mut excluded = Vec::with_capacity(ids.len());
        for id in &mut ids {
            excluded.push(WEBAUTHN_CREDENTIAL {
                dwVersion: WEBAUTHN_CREDENTIAL_CURRENT_VERSION,
                cbId: u32::try_from(id.len())?,
                pbId: id.as_mut_ptr(),
                pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
            });
        }
        // SAFETY: the options are numbers and pointers, all of which may be
        // zero; version 4 reads only up to bPreferResidentKey.
        let mut options: WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS =
            unsafe { std::mem::zeroed() };
        options.dwVersion = WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS_VERSION_4;
        options.dwTimeoutMilliseconds = creation.timeout_ms;
        // In a new credential's options, the list is of those to leave out.
        options.CredentialList = WEBAUTHN_CREDENTIALS {
            cCredentials: u32::try_from(excluded.len())?,
            pCredentials: if excluded.is_empty() {
                null_mut()
            } else {
                excluded.as_mut_ptr()
            },
        };
        options.dwAuthenticatorAttachment = match creation.attachment.as_str() {
            "platform" => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_PLATFORM,
            "cross-platform" => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_CROSS_PLATFORM,
            _ => WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
        };
        options.bRequireResidentKey = i32::from(creation.resident_key == "required");
        options.bPreferResidentKey = i32::from(creation.resident_key == "preferred");
        options.dwUserVerificationRequirement = verification(&creation.user_verification);
        options.dwAttestationConveyancePreference = match creation.attestation.as_str() {
            "direct" | "enterprise" => WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_DIRECT,
            "indirect" => WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_INDIRECT,
            "none" => WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE,
            _ => WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_ANY,
        };
        let mut answer: *mut WEBAUTHN_CREDENTIAL_ATTESTATION = null_mut();
        // SAFETY: every pointer points at memory alive until the call
        // returns; Windows' dialog goes over the window in front, BACKCORD's.
        let code = unsafe {
            WebAuthNAuthenticatorMakeCredential(
                GetForegroundWindow(),
                &rp,
                &user,
                &parameters,
                &client_data,
                &options,
                &mut answer,
            )
        };
        if code < 0 || answer.is_null() {
            return Err(refused(code));
        }
        // SAFETY: Windows answered with an attestation, read here and
        // freed once copied. dwUsedTransport is there from version 3.
        let attestation = unsafe {
            let made = &*answer;
            let used = if made.dwVersion >= 3 {
                made.dwUsedTransport
            } else {
                0
            };
            let transports: Vec<&'static str> = [
                (WEBAUTHN_CTAP_TRANSPORT_USB, "usb"),
                (WEBAUTHN_CTAP_TRANSPORT_NFC, "nfc"),
                (WEBAUTHN_CTAP_TRANSPORT_BLE, "ble"),
                (WEBAUTHN_CTAP_TRANSPORT_INTERNAL, "internal"),
                (WEBAUTHN_CTAP_TRANSPORT_HYBRID, "hybrid"),
            ]
            .into_iter()
            .filter(|(bit, _)| used & bit != 0)
            .map(|(_, name)| name)
            .collect();
            let copied = Attestation {
                credential_id: bytes(made.pbCredentialId, made.cbCredentialId),
                attestation_object: bytes(made.pbAttestationObject, made.cbAttestationObject),
                client_data_json,
                attachment: if used & WEBAUTHN_CTAP_TRANSPORT_INTERNAL != 0 {
                    Some("platform")
                } else if used != 0 {
                    Some("cross-platform")
                } else {
                    None
                },
                transports,
            };
            WebAuthNFreeCredentialAttestation(answer);
            copied
        };
        if attestation.credential_id.is_empty() || attestation.attestation_object.is_empty() {
            anyhow::bail!("Windows made a passkey Discord can't take.");
        }
        Ok(attestation)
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

    const CREATION: &str = r#"{"publicKey":{"challenge":"bmV3LWtleQ","timeout":60000,"rp":{"id":"discord.com","name":"Discord"},"user":{"id":"MTIz","name":"alice","displayName":"Alice"},"pubKeyCredParams":[{"type":"public-key","alg":-7},{"type":"public-key","alg":-257}],"excludeCredentials":[{"type":"public-key","id":"a2V5LW9uZQ"}],"authenticatorSelection":{"residentKey":"preferred","userVerification":"required"},"attestation":"none"}}"#;

    #[test]
    fn discords_creation_options_give_the_account_and_what_to_leave_out() {
        let creation = Creation::parse(CREATION).unwrap();
        assert_eq!(creation.challenge, b"new-key");
        assert_eq!(creation.rp_id, "discord.com");
        assert_eq!(creation.user_id, b"123");
        assert_eq!(creation.user_name, "alice");
        assert_eq!(creation.user_display_name, "Alice");
        assert_eq!(creation.algorithms, [-7, -257]);
        assert_eq!(creation.exclude, [b"key-one".to_vec()]);
        assert_eq!(creation.resident_key, "preferred");
        assert_eq!(creation.user_verification, "required");
        assert_eq!(
            creation.client_data_json(),
            r#"{"type":"webauthn.create","challenge":"bmV3LWtleQ","origin":"https://discord.com","crossOrigin":false}"#
        );
        // Without a user handle there's no account to make it for.
        assert!(Creation::parse(r#"{"publicKey":{"challenge":"bmV3"}}"#).is_err());
        // With no algorithms named, a browser's defaults.
        let bare = Creation::parse(r#"{"challenge":"bmV3","user":{"id":"MTIz"}}"#).unwrap();
        assert_eq!(bare.algorithms, [-7, -257]);
        assert_eq!(bare.resident_key, "discouraged");
    }

    #[test]
    fn a_new_credential_is_the_json_a_browser_gives() {
        let creation = Creation::parse(CREATION).unwrap();
        let made = Attestation {
            credential_id: b"key-two".to_vec(),
            attestation_object: vec![0xa3, 1],
            client_data_json: creation.client_data_json(),
            transports: vec!["internal"],
            attachment: Some("platform"),
        };
        let credential: Value = serde_json::from_str(&made.credential_json()).unwrap();
        assert_eq!(credential["id"], "a2V5LXR3bw");
        assert_eq!(credential["rawId"], credential["id"]);
        assert_eq!(credential["authenticatorAttachment"], "platform");
        assert_eq!(credential["response"]["attestationObject"], "owE");
        assert_eq!(credential["response"]["transports"], json!(["internal"]));
        assert_eq!(format!("{made:?}"), "Attestation(..)");
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn without_windows_a_new_passkey_says_so() {
        let error = register(CREATION).await.unwrap_err();
        assert!(error.to_string().contains("only on Windows"), "{error}");
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn without_windows_a_passkey_says_so() {
        let error = sign(OPTIONS).await.unwrap_err();
        assert!(error.to_string().contains("only on Windows"), "{error}");
    }
}
