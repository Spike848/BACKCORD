//! The secrets Settings keep in `layout.json` (services' API keys, a bot's
//! token, webhooks' addresses, the Authenticator's keys, IRC Bridge's
//! password), each encrypted where it stands with the key the cache's files
//! are, which the OS credential store has: the file, a copy of it or a
//! synced folder says none of them. The rest of the file stays readable.
//!
//! One is replaced only once what it became opened again to the same words.
//! Without the credential store they stay as they were; one that doesn't
//! open (the file came from another computer) stays sealed, rather than
//! lost under the next change.

use std::{
    collections::BTreeSet,
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::Engine;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{
        Aead, Payload,
        rand_core::{OsRng, RngCore},
    },
};
use serde_json::Value;

use crate::cache::Key;

/// How a sealed value starts, and which version of this it is.
const PREFIX: &str = "bck-sealed-1:";
const NONCE: usize = 24;

/// Words that make a key a secret's, wherever it is in the file.
const WORDS: &[&str] = &[
    "token",
    "password",
    "secret",
    "api_key",
    "totp_keys",
    "deepl_key",
    "translate_key",
    "tenor_key",
    "giphy_key",
    "jellyfin_key",
    "share_key",
    "gift_webhook",
    "bridge_webhook",
    "webhook_url",
    "vless_link",
];

/// Whether `text`, kept under `name`, is a secret to seal.
fn seals(name: &str, text: &str) -> bool {
    if text.is_empty() || text.starts_with(PREFIX) {
        return false;
    }
    // A bot's folder and environment, with its token; a proxy's login, and
    // that of Voice Relay's server.
    match name {
        "bots" => return true,
        "proxy" | "relay_server" => return text.contains('@'),
        // Its hash, which taking out of the file by hand takes the lock away.
        "app_lock_password_hash" => return false,
        _ => {}
    }
    // Secret Guard's own switches and lists hold no secret.
    !name.starts_with("secret_guard") && WORDS.iter().any(|word| name.contains(word))
}

fn seal_with(key: &Key, name: &str, text: &str) -> Option<String> {
    let mut nonce = [0; NONCE];
    OsRng.fill_bytes(&mut nonce);
    let sealed = XChaCha20Poly1305::new(key.into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: text.as_bytes(),
                aad: name.as_bytes(),
            },
        )
        .ok()?;
    let mut bytes = nonce.to_vec();
    bytes.extend(sealed);
    let sealed = format!(
        "{PREFIX}{}",
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(bytes)
    );
    // Read back before it takes the place of the words.
    (open_with(key, name, &sealed).as_deref() == Some(text)).then_some(sealed)
}

fn open_with(key: &Key, name: &str, sealed: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(sealed.strip_prefix(PREFIX)?)
        .ok()?;
    let (nonce, sealed) = bytes.split_at_checked(NONCE)?;
    let text = XChaCha20Poly1305::new(key.into())
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: sealed,
                aad: name.as_bytes(),
            },
        )
        .ok()?;
    String::from_utf8(text).ok()
}

/// Whether `text` is a secret that didn't open, still as it's sealed. Every
/// copy of the file says it, so it's no password to let anyone in with.
pub fn is_sealed(text: &str) -> bool {
    text.trim_start().starts_with(PREFIX)
}

/// Every text of `value` with its key's name, at any depth.
fn each(value: &mut Value, act: &mut dyn FnMut(&str, &mut String)) {
    match value {
        Value::Object(keys) => {
            for (name, inner) in keys {
                match inner {
                    Value::String(text) => act(name, text),
                    inner => each(inner, act),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                each(item, act);
            }
        }
        _ => {}
    }
}

/// Whether `layout` has a secret in the clear.
pub fn has_plain(layout: &Value) -> bool {
    match layout {
        Value::Object(keys) => keys.iter().any(|(name, inner)| plain(name, inner)),
        Value::Array(items) => items.iter().any(has_plain),
        _ => false,
    }
}

/// Whether `inner`, kept under `name`, is or has a secret in the clear.
fn plain(name: &str, inner: &Value) -> bool {
    match inner {
        Value::String(text) => seals(name, text),
        inner => has_plain(inner),
    }
}

/// `layout`'s own keys that are or have a secret in the clear.
pub fn plain_keys(layout: &Value) -> BTreeSet<String> {
    layout
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, inner)| plain(name, inner))
        .map(|(name, _)| name.clone())
        .collect()
}

fn has_sealed(layout: &Value) -> bool {
    match layout {
        Value::String(text) => text.starts_with(PREFIX),
        Value::Object(keys) => keys.values().any(has_sealed),
        Value::Array(items) => items.iter().any(has_sealed),
        _ => false,
    }
}

/// How long after the credential store gave no key it's asked again.
const ASK_AGAIN: Duration = Duration::from_secs(5 * 60);

/// The key once the credential store gave it, and when it last didn't.
#[derive(Default)]
struct Asked {
    key: Option<Key>,
    failed: Option<Instant>,
}

impl Asked {
    /// Whether to ask: it gave none, not within [`ASK_AGAIN`].
    fn due(&self, now: Instant) -> bool {
        self.key.is_none()
            && self
                .failed
                .is_none_or(|failed| now.saturating_duration_since(failed) >= ASK_AGAIN)
    }

    /// Takes what it answered at `now`. One given stays.
    fn answered(&mut self, now: Instant, key: Option<Key>) {
        self.key = self.key.or(key);
        self.failed = self.key.is_none().then_some(now);
    }
}

/// The last answer, never held while the credential store is asked.
static ASKED: Mutex<Asked> = Mutex::new(Asked {
    key: None,
    failed: None,
});

fn asked() -> std::sync::MutexGuard<'static, Asked> {
    ASKED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether the credential store is to be asked for the key: once in a run,
/// or again a while after it failed (busy as the system starts, say), rather
/// than leaving what Settings keep in the clear until BACKCORD restarts.
pub fn waits() -> bool {
    asked().due(Instant::now())
}

/// Whether the credential store hasn't answered yet in this run: not that it
/// answered with none, which leaves the secrets as written.
pub fn unanswered() -> bool {
    let asked = asked();
    asked.key.is_none() && asked.failed.is_none()
}

/// Asks the credential store for the key when it's to be asked ([`waits`]),
/// and waits for its answer: seconds where it fails. So never on the
/// window's thread once it shows, nor holding what that thread takes.
pub fn ask() {
    ask_with(|| {
        crate::token::cache_key()
            .inspect_err(|error| {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "Settings' secrets can't be sealed or opened"
                );
            })
            .ok()
    });
}

fn ask_with(store: impl FnOnce() -> Option<Key>) {
    static ASKING: Mutex<()> = Mutex::new(());
    let _asking = ASKING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // Another may have asked meanwhile.
    if !waits() {
        return;
    }
    let key = store();
    asked().answered(Instant::now(), key);
}

/// The key as last answered. When it's to be asked for, a thread of its own
/// does, for the next time.
fn key() -> Option<Key> {
    static GOING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::Relaxed;
    let key = asked().key;
    if key.is_none() && waits() && !GOING.swap(true, Relaxed) {
        let spawned = std::thread::Builder::new()
            .name("backcord-secrets-key".into())
            .spawn(|| {
                ask();
                GOING.store(false, Relaxed);
            });
        if let Err(error) = spawned {
            GOING.store(false, Relaxed);
            tracing::warn!(%error, "the key of Settings' secrets isn't asked for");
        }
    }
    key
}

/// Seals `layout`'s secrets in the clear, as it's about to be written, with
/// the key as last answered: who may wait for it calls [`ask`] first.
pub fn seal(layout: &mut Value) {
    if has_plain(layout)
        && let Some(key) = key()
    {
        seal_all(&key, layout);
    }
}

/// [`seal`] with `key`.
pub fn seal_all(key: &Key, layout: &mut Value) {
    each(layout, &mut |name, text| {
        if seals(name, text)
            && let Some(sealed) = seal_with(key, name, text)
        {
            *text = sealed;
        }
    });
}

/// Opens `layout`'s sealed secrets, as it was read. The first time in a run
/// it waits for the key: that's as BACKCORD starts, with no window yet.
pub fn open(layout: &mut Value) {
    if !has_sealed(layout) {
        return;
    }
    if unanswered() {
        ask();
    }
    if let Some(key) = key() {
        open_all(&key, layout);
    }
}

fn open_all(key: &Key, layout: &mut Value) {
    each(layout, &mut |name, text| {
        if !text.starts_with(PREFIX) {
            return;
        }
        match open_with(key, name, text) {
            Some(opened) => *text = opened,
            None => tracing::warn!(name, "a secret in layout.json doesn't open with this key"),
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn secrets_are_sealed_where_they_stand_and_open_again() {
        let plain = json!({
            "theme": "sakura",
            "deepl_key": "PLACEHOLDER-1",
            "app_lock_password_hash": "a hash",
            "secret_guard_keys": "a list",
            "proxy": "socks5://127.0.0.1:9050",
            "mq9_text": {"llm_api_key": "PLACEHOLDER-2", "llm_url": "http://localhost"},
            "mr5_text": {"bots": "PLACEHOLDER-3"},
            "zoom": 1.25,
        });
        assert!(has_plain(&plain));
        let mut layout = plain.clone();
        seal_all(&[3; 32], &mut layout);
        let written = layout.to_string();
        assert!(!written.contains("PLACEHOLDER"));
        assert!(!has_plain(&layout), "and once is enough");
        for key in [
            "theme",
            "app_lock_password_hash",
            "secret_guard_keys",
            "proxy",
            "zoom",
        ] {
            assert_eq!(layout[key], plain[key]);
        }
        assert_eq!(layout["mq9_text"]["llm_url"], "http://localhost");
        let mut opened = layout.clone();
        open_all(&[3; 32], &mut opened);
        assert_eq!(opened, plain);
        // Another computer's key opens none, and loses none.
        let mut other = layout.clone();
        open_all(&[4; 32], &mut other);
        assert_eq!(other, layout);
        // What reads them can tell.
        assert!(is_sealed(other["deepl_key"].as_str().unwrap()));
        assert!(!is_sealed(opened["deepl_key"].as_str().unwrap()));
    }

    #[test]
    fn a_voice_relays_login_is_sealed_with_a_scheme_or_without() {
        for server in [
            "socks5://me:PLACEHOLDER@relay.example:1080",
            "me:PLACEHOLDER@relay.example:1080",
        ] {
            let plain = json!({"mr1_text": {"relay_server": server}});
            let mut layout = plain.clone();
            seal_all(&[3; 32], &mut layout);
            assert!(!layout.to_string().contains("PLACEHOLDER"));
            open_all(&[3; 32], &mut layout);
            assert_eq!(layout, plain);
        }
        assert!(!has_plain(
            &json!({"mr1_text": {"relay_server": "relay.example:1080"}})
        ));
    }

    #[test]
    fn a_key_the_store_did_not_give_is_asked_for_again_later() {
        let start = Instant::now();
        let mut asked = Asked::default();
        assert!(asked.due(start));
        asked.answered(start, None);
        assert!(!asked.due(start + ASK_AGAIN / 2), "asked too soon");
        let later = start + ASK_AGAIN;
        assert!(asked.due(later));
        asked.answered(later, Some([3; 32]));
        // Once given, never asked again, nor lost.
        let after = later + ASK_AGAIN * 2;
        assert!(!asked.due(after));
        asked.answered(after, None);
        assert_eq!(asked.key, Some([3; 32]));
        assert!(!asked.due(after + ASK_AGAIN));
    }

    /// The credential store asked as the settings were held, up to seconds,
    /// froze the window at its next change.
    #[test]
    fn nobody_sealing_waits_for_the_credential_store() {
        let (going, started) = std::sync::mpsc::channel();
        let (answer, answers) = std::sync::mpsc::channel();
        let asking = std::thread::spawn(move || {
            ask_with(|| {
                going.send(()).expect("heard");
                answers.recv().expect("an answer")
            });
        });
        started.recv().expect("it's asked");
        let (done, sealed) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut layout = json!({"deepl_key": "PLACEHOLDER"});
            seal(&mut layout);
            done.send(layout).ok();
        });
        let mut layout = sealed
            .recv_timeout(Duration::from_secs(5))
            .expect("sealing didn't wait");
        assert!(has_plain(&layout), "no answer yet");
        answer.send(Some([3; 32])).expect("it waits for it");
        asking.join().expect("answered");
        seal(&mut layout);
        assert!(!has_plain(&layout));
    }

    #[test]
    fn the_keys_with_a_secret_in_the_clear_are_told() {
        let mut layout = json!({
            "theme": "sakura",
            "deepl_key": "PLACEHOLDER",
            "mq9_text": {"llm_url": "http://localhost", "llm_api_key": "PLACEHOLDER"},
            "hooks": [{"webhook_url": "PLACEHOLDER"}],
        });
        let keys = plain_keys(&layout);
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        assert_eq!(keys, ["deepl_key", "hooks", "mq9_text"]);
        seal_all(&[3; 32], &mut layout);
        assert!(plain_keys(&layout).is_empty());
    }

    #[test]
    fn a_secret_opens_only_under_its_own_name() {
        let sealed = seal_with(&[3; 32], "deepl_key", "PLACEHOLDER").expect("sealed");
        assert_eq!(
            open_with(&[3; 32], "deepl_key", &sealed).as_deref(),
            Some("PLACEHOLDER")
        );
        assert_eq!(open_with(&[3; 32], "tenor_key", &sealed), None);
        assert_eq!(open_with(&[3; 32], "deepl_key", PREFIX), None);
    }
}
