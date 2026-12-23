//! The key pair this account signs with in end-to-end encrypted calls, which
//! its verification codes come from. As the public protocol has it
//! (<https://daveprotocol.com/#signature-keypairs>), each call has a new
//! one, its streams the same one, and an account that chose persistent
//! codes keeps one for as long as it stays signed in: its private half in
//! the OS credential store, never sent, its public half given to Discord
//! once, so others' clients can tell it's this account's.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use davey::SigningKeyPair;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::Api;

/// The most a call waits for the kept key, beside asking Discord to join:
/// past it, the call has a key of its own.
const LONGEST: Duration = Duration::from_secs(1);

/// The protocol's version of these keys: P-256.
const KEY_VERSION: u8 = 1;

static PERSISTENT: AtomicBool = AtomicBool::new(false);
/// The key of the call going on, or the last one's.
static CURRENT: Mutex<Option<Key>> = Mutex::new(None);
/// Each account's sign-in as Discord names it in READY, by user id: a kept
/// key is good for one.
static SIGN_INS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
/// The kept key, by user id, once read and given to Discord.
static KEPT: Mutex<BTreeMap<String, Kept>> = Mutex::new(BTreeMap::new());

/// A signing key pair. What it prints is its public half's length alone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    private: Vec<u8>,
    public: Vec<u8>,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Key({} bytes)", self.public.len())
    }
}

impl Key {
    fn generate() -> Self {
        let pair = SigningKeyPair::generate();
        Self {
            private: pair.private,
            public: pair.public,
        }
    }

    pub(crate) fn pair(&self) -> SigningKeyPair {
        SigningKeyPair {
            private: self.private.clone(),
            public: self.public.clone(),
        }
    }

    /// What tells Discord the public half is this sign-in's: the key, and
    /// the private half's signature of it.
    fn upload(&self, sign_in: &str) -> Result<Value> {
        let signing = SigningKey::from_slice(&self.private)
            .map_err(|_| anyhow::anyhow!("the kept key isn't one"))?;
        let signature: Signature = signing.sign(&signed(sign_in, &self.public));
        let data = |bytes: &[u8]| {
            format!(
                "data:application/octet-stream;base64,{}",
                STANDARD.encode(bytes)
            )
        };
        Ok(json!({
            "key_version": KEY_VERSION,
            "public_key": data(&self.public),
            "signature": data(signature.to_der().as_bytes()),
        }))
    }
}

/// What the credential store keeps for an account.
#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    /// The sign-in it was made for: another gets a new key.
    sign_in: String,
    key: Key,
    /// Discord has the public half.
    uploaded: bool,
}

/// Whether the codes others compare stay the same from call to call; from
/// the next call on.
pub fn set_persistent(on: bool) {
    PERSISTENT.store(on, Ordering::Relaxed);
}

/// READY named `user`'s sign-in, if it did.
pub(crate) fn signed_in(user: &str, sign_in: Option<&str>) {
    let mut sign_ins = lock(&SIGN_INS);
    match sign_in {
        Some(sign_in) => sign_ins.insert(user.to_owned(), sign_in.to_owned()),
        None => sign_ins.remove(user),
    };
}

/// Chooses the key of the call about to connect: the account's kept one
/// where it asked for that and it can be had in time, or a new one.
pub(crate) async fn prepare(api: Arc<Api>, user: Option<String>) {
    let kept = match user {
        Some(user) if PERSISTENT.load(Ordering::Relaxed) => persistent(api, user).await,
        _ => None,
    };
    adopt(kept.unwrap_or_else(Key::generate));
}

/// Takes the call's key: a stream's worker is told its call's.
pub fn adopt(key: Key) {
    *lock(&CURRENT) = Some(key);
}

/// The key of the call going on.
pub fn current() -> Option<Key> {
    lock(&CURRENT).clone()
}

async fn persistent(api: Arc<Api>, user: String) -> Option<Key> {
    let sign_in = lock(&SIGN_INS).get(&user).cloned();
    let Some(sign_in) = sign_in else {
        tracing::info!("Discord named no sign-in to keep a verification key for");
        return None;
    };
    if let Some(kept) = lock(&KEPT).get(&user)
        && kept.sign_in == sign_in
    {
        return Some(kept.key.clone());
    }
    // It goes on past the wait, for the next call.
    let ready = tokio::spawn(async move { ready(&api, user, sign_in).await });
    match tokio::time::timeout(LONGEST, ready).await {
        Ok(Ok(Ok(key))) => Some(key),
        Ok(Ok(Err(error))) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "no lasting verification key; this call has its own"
            );
            None
        }
        Ok(Err(_)) => None,
        Err(_) => {
            tracing::warn!("the lasting verification key took too long; this call has its own");
            None
        }
    }
}

/// The key kept for `user`'s sign-in, made and given to Discord if it
/// wasn't yet. Only one both kept and given to Discord is used.
async fn ready(api: &Api, user: String, sign_in: String) -> Result<Key> {
    let read = {
        let user = user.clone();
        blocking(move || crate::token::dave_key(&user)).await?
    };
    let kept = read
        .and_then(|kept| serde_json::from_str::<Kept>(&kept).ok())
        .filter(|kept| kept.sign_in == sign_in);
    let kept = match kept {
        Some(kept) if kept.uploaded => kept,
        kept => {
            let mut kept = kept.unwrap_or_else(|| Kept {
                key: Key::generate(),
                sign_in,
                uploaded: false,
            });
            keep(&user, &kept).await?;
            api.upload_voice_key(&kept.key.upload(&kept.sign_in)?)
                .await
                .context("Discord didn't take the public key")?;
            kept.uploaded = true;
            keep(&user, &kept).await?;
            kept
        }
    };
    let key = kept.key.clone();
    lock(&KEPT).insert(user, kept);
    Ok(key)
}

async fn keep(user: &str, kept: &Kept) -> Result<()> {
    let (user, kept) = (user.to_owned(), serde_json::to_string(kept)?);
    blocking(move || crate::token::keep_dave_key(&user, &kept)).await
}

/// The credential store answers in its own time, off the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .context("the credential store didn't answer")?
}

/// What the private key signs: MLS's SignWithLabel (RFC 9420, 5.1.2) of
/// the sign-in and the public key.
fn signed(sign_in: &str, public: &[u8]) -> Vec<u8> {
    let mut content = Vec::with_capacity(sign_in.len() + 1 + public.len());
    content.extend_from_slice(sign_in.as_bytes());
    content.push(b':');
    content.extend_from_slice(public);
    let mut signed = Vec::with_capacity(content.len() + 40);
    for part in [b"MLS 1.0 DiscordSelfSignature".as_slice(), &content] {
        // MLS's lengths: one byte under 64, or two marked by the top bits.
        // A sign-in and a key are far under the 16,383 those hold.
        if part.len() < 64 {
            signed.push(part.len() as u8);
        } else {
            signed.extend_from_slice(&(0x4000 | part.len() as u16).to_be_bytes());
        }
        signed.extend_from_slice(part);
    }
    signed
}

fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use p256::ecdsa::{VerifyingKey, signature::Verifier};

    use super::*;

    #[test]
    fn signs_its_public_half_for_the_sign_in() {
        let key = Key::generate();
        let upload = key.upload("a-sign-in").unwrap();
        assert_eq!(upload["key_version"], 1);
        let bytes = |field: &str| {
            let data = upload[field].as_str().unwrap();
            let data = data
                .strip_prefix("data:application/octet-stream;base64,")
                .unwrap();
            STANDARD.decode(data).unwrap()
        };
        assert_eq!(bytes("public_key"), key.public);
        let signature = Signature::from_der(&bytes("signature")).unwrap();
        let verifying = VerifyingKey::from_sec1_bytes(&key.public).unwrap();
        verifying
            .verify(&signed("a-sign-in", &key.public), &signature)
            .unwrap();
        assert!(
            verifying
                .verify(&signed("another", &key.public), &signature)
                .is_err()
        );
    }

    #[test]
    fn lengths_go_as_mls_writes_them() {
        let text = signed("id", &[7; 65]);
        assert_eq!(text[0], 0x1c);
        assert_eq!(&text[1..29], b"MLS 1.0 DiscordSelfSignature");
        // "id:" and 65 bytes: 68, over the 63 one byte holds.
        assert_eq!(&text[29..34], &[0x40, 68, b'i', b'd', b':']);
        assert_eq!(text.len(), 31 + 68);
    }

    #[test]
    fn never_prints_the_private_half() {
        let key = Key {
            private: vec![123; 32],
            public: vec![4; 65],
        };
        assert_eq!(format!("{key:?}"), "Key(65 bytes)");
    }
}
