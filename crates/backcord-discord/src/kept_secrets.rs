//! The secrets Settings keep in `layout.json` (services' API keys, a bot's
//! token, webhooks' addresses, the Authenticator's keys, IRC Bridge's
//! password), each encrypted where it stands with the key the cache's files
//! are, which the OS credential store has: the file, a copy of it or a
//! synced folder says none of them. So are the topics muted ([`PRIVATE`]).
//! The rest of the file stays readable.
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

/// The maps of `layout.json` whose every text is the person's own, whatever
/// its key: each is sealed under its key's name, as a secret is, so a
/// BACKCORD from before opens them too.
const PRIVATE: &[&str] = &["mt1_text"];

/// Maps kept as they read. One of their texts found sealed is opened all the
/// same.
const READABLE: &[&str] = &["notes_by_room", "ms1_text"];

/// Whether every text in the map `name` is sealed ([`PRIVATE`]). Unlike a
/// secret, one is copied and backed up with the other settings.
pub fn is_private(name: &str) -> bool {
    PRIVATE.contains(&name)
}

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

/// Every text of `value` with its key's name, at any depth, and whether
/// it's in a private map, as those of `value` itself are when `private`.
fn each(value: &mut Value, private: bool, act: &mut dyn FnMut(&str, bool, &mut String)) {
    match value {
        Value::Object(keys) => {
            for (name, inner) in keys {
                match inner {
                    Value::String(text) => act(name, private, text),
                    inner => each(inner, private || is_private(name), act),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                each(item, private, act);
            }
        }
        _ => {}
    }
}

/// Whether `text`, kept under `name` and in a private map or not, is to be
/// sealed.
fn to_seal(name: &str, private: bool, text: &str) -> bool {
    seals(name, text) || (private && !text.is_empty() && !text.starts_with(PREFIX))
}

/// Whether `layout` has a secret in the clear.
pub fn has_plain(layout: &Value) -> bool {
    has_plain_in(layout, false)
}

fn has_plain_in(layout: &Value, private: bool) -> bool {
    match layout {
        Value::Object(keys) => keys.iter().any(|(name, inner)| plain(name, private, inner)),
        Value::Array(items) => items.iter().any(|item| has_plain_in(item, private)),
        _ => false,
    }
}

/// Whether `inner`, kept under `name` and in a private map or not, is or has
/// a secret in the clear.
fn plain(name: &str, private: bool, inner: &Value) -> bool {
    match inner {
        Value::String(text) => to_seal(name, private, text),
        inner => has_plain_in(inner, private || is_private(name)),
    }
}

/// `layout`'s own keys that are or have a secret in the clear.
pub fn plain_keys(layout: &Value) -> BTreeSet<String> {
    layout
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, inner)| plain(name, false, inner))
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

/// What's told that the key came after all, for what was read without it.
type OnKey = Box<dyn Fn() + Send>;

static ON_KEY: Mutex<Option<OnKey>> = Mutex::new(None);

/// Has `tell` hear, from a thread that asks, that the credential store gave
/// the key after failing to: what's still sealed may open now ([`reads`]).
pub fn on_key(tell: impl Fn() + Send + 'static) {
    *ON_KEY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Box::new(tell));
}

/// Asks for the key now and then, for an hour, while the credential store
/// gives none: nothing else would, until a secret is written. For who has read
/// something that didn't open.
pub fn ask_until_given() {
    const TIMES: usize = 12;
    if asked().key.is_some() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("backcord-secrets-wait".into())
        .spawn(|| {
            for _ in 0..TIMES {
                std::thread::sleep(ASK_AGAIN + Duration::from_secs(1));
                ask();
                if asked().key.is_some() {
                    return;
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "the key of Settings' secrets isn't asked for again");
    }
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
    let late = asked().failed.is_some();
    let key = store();
    asked().answered(Instant::now(), key);
    if late
        && key.is_some()
        && let Some(tell) = &*ON_KEY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    {
        tell();
    }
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
    each(layout, false, &mut |name, private, text| {
        if to_seal(name, private, text)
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

/// Opens what's sealed in the private maps of `layout` and the [`READABLE`]
/// ones, for a file that isn't this computer's alone, as a backup is; what
/// doesn't open is left out, and told: its map's name and its own.
pub fn open_private(layout: &mut serde_json::Map<String, Value>) -> Vec<(String, String)> {
    open_private_with(layout, open)
}

/// [`open_private`] with `key`, or none.
pub fn open_private_by(
    key: Option<&Key>,
    layout: &mut serde_json::Map<String, Value>,
) -> Vec<(String, String)> {
    open_private_with(layout, |map| {
        if let Some(key) = key {
            open_all(key, map);
        }
    })
}

fn open_private_with(
    layout: &mut serde_json::Map<String, Value>,
    open: impl Fn(&mut Value),
) -> Vec<(String, String)> {
    let mut closed = Vec::new();
    for name in PRIVATE.iter().chain(READABLE) {
        let Some(map) = layout.get_mut(*name).filter(|map| has_sealed(map)) else {
            continue;
        };
        open(map);
        if let Some(keys) = map.as_object_mut() {
            keys.retain(|key, inner| {
                let opened = !has_sealed(inner);
                if !opened {
                    closed.push(((*name).to_owned(), key.clone()));
                }
                opened
            });
        }
    }
    closed
}

/// Whether what's kept under `name` reads, so that it may be written over: for
/// whoever edits the person's words or a list of secrets. One still sealed is
/// opened where it stands if the key is there by now, and else stays: written
/// over, it'd be lost, though it may open later or on another computer.
pub fn reads(name: &str, kept: Option<&mut String>) -> bool {
    reads_by(key, name, kept)
}

/// [`reads`] with the key that `key` gives, asked only for a sealed one.
pub fn reads_by(key: impl FnOnce() -> Option<Key>, name: &str, kept: Option<&mut String>) -> bool {
    let Some(text) = kept else {
        return true;
    };
    if !is_sealed(text) {
        return true;
    }
    let Some(opened) = key().and_then(|key| open_with(&key, name, text)) else {
        return false;
    };
    *text = opened;
    true
}

fn open_all(key: &Key, layout: &mut Value) {
    each(layout, false, &mut |name, _, text| {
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
    fn muted_topics_are_sealed_whole_and_notes_and_hours_stay_readable() {
        let plain = json!({
            "notes_by_room": {"discord:1:2": "PLACEHOLDER", "discord:3": ""},
            "ms1_text": {"hours:discord:1": "PLACEHOLDER", "workspace_lit": "2"},
            "mt1_text": {"topic:discord:1:2|3": "9|PLACEHOLDER"},
            "mq9_text": {"llm_url": "http://localhost"},
        });
        assert_eq!(
            plain_keys(&plain).into_iter().collect::<Vec<_>>(),
            ["mt1_text"]
        );
        let mut layout = plain.clone();
        seal_all(&[3; 32], &mut layout);
        assert!(!layout["mt1_text"].to_string().contains("PLACEHOLDER"));
        assert!(!has_plain(&layout), "and once is enough");
        for readable in ["notes_by_room", "ms1_text", "mq9_text"] {
            assert_eq!(layout[readable], plain[readable]);
        }
        // Under its own name alone, as an earlier BACKCORD opens them.
        let topic = "topic:discord:1:2|3";
        let sealed = layout["mt1_text"][topic].as_str().expect("a topic");
        assert_eq!(
            open_with(&[3; 32], topic, sealed).as_deref(),
            Some("9|PLACEHOLDER")
        );
        open_all(&[3; 32], &mut layout);
        assert_eq!(layout, plain);
    }

    #[test]
    fn a_backup_takes_private_words_open_or_not_at_all() {
        let sealed = seal_with(&[9; 32], "discord:1", "PLACEHOLDER").expect("sealed");
        let Value::Object(mut layout) = json!({
            "notes_by_room": {
                "discord:1": sealed,
                "discord:2": seal_with(&[3; 32], "discord:2", "read"),
            },
            "deepl_key": sealed,
        }) else {
            unreachable!("an object");
        };
        let closed = open_private_by(Some(&[3; 32]), &mut layout);
        assert_eq!(closed, [("notes_by_room".into(), "discord:1".into())]);
        assert_eq!(layout["notes_by_room"], json!({"discord:2": "read"}));
        assert!(
            has_sealed(&layout["deepl_key"]),
            "secrets stay as they were"
        );
    }

    #[test]
    fn what_is_sealed_reads_once_its_key_is_there() {
        let sealed = seal_with(&[3; 32], "discord:1", "PLACEHOLDER").expect("sealed");
        let mut kept = sealed.clone();
        assert!(!reads_by(|| None, "discord:1", Some(&mut kept)));
        assert!(!reads_by(|| Some([9; 32]), "discord:1", Some(&mut kept)));
        assert_eq!(kept, sealed, "it stays");
        assert!(reads_by(|| Some([3; 32]), "discord:1", Some(&mut kept)));
        assert_eq!(kept, "PLACEHOLDER");
        let unasked = || -> Option<Key> { unreachable!("no key is needed") };
        assert!(reads_by(unasked, "discord:1", Some(&mut kept)));
        assert!(reads_by(unasked, "discord:1", None));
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
