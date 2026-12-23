//! Cookies Discord's servers set, sent back on later requests as any HTTP
//! client that keeps cookies would. Discord sets device cookies on its first
//! answer, and Cloudflare, in front of it, sets its own for rate limiting and
//! bot management. Dropping them makes every request look like a new device.
//!
//! One jar serves every Discord request in the process, as a browser's does.
//! Persistent cookies are saved in BACKCORD's data directory and load on the next
//! start; session cookies end with the process. With a test server the jar
//! stays in memory.

use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

use cookie_store::{CookieStore, RawCookie};
use reqwest::header::HeaderValue;
use url::Url;

use crate::client;

/// The cookies, and the file they're saved in.
#[derive(Default)]
pub struct Jar {
    store: Mutex<CookieStore>,
    file: Mutex<Option<PathBuf>>,
    /// The last JSON saved, and which change of the store it was: a save
    /// that changes nothing isn't written, nor one older than the last.
    saved: Mutex<(u64, Vec<u8>)>,
    /// Counts the store's changes.
    changes: std::sync::atomic::AtomicU64,
}

static JAR: LazyLock<Arc<Jar>> = LazyLock::new(Arc::default);

/// The process's jar, for an HTTP client.
pub(crate) fn jar() -> Arc<Jar> {
    JAR.clone()
}

/// Loads cookies saved in `file`, and saves them there from now on.
pub fn keep_in(file: PathBuf) {
    if client::test_server().is_some() {
        return;
    }
    match std::fs::read(&file) {
        Ok(saved) => {
            let plain = !saved.starts_with(MAGIC);
            let store = unseal(&saved).and_then(|json| {
                cookie_store::serde::json::load(std::io::Cursor::new(json))
                    .map_err(|error| anyhow::anyhow!("{error}"))
            });
            match store {
                Ok(store) => {
                    // Kept in the clear by an earlier version: sealed now.
                    if plain && let Err(error) = write(&file, &store) {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "could not seal the Discord cookies"
                        );
                    }
                    *JAR.store.lock().unwrap() = store;
                }
                Err(error) => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not read the saved Discord cookies"
                    );
                    // They're good, and the key may come back: this run's
                    // stay in memory rather than going over them.
                    if error.is::<NoKey>() {
                        return;
                    }
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        // As above: the file may be good.
        Err(error) => {
            tracing::warn!(%error, "could not open the saved Discord cookies");
            return;
        }
    }
    *JAR.file.lock().unwrap() = Some(file);
}

impl Jar {
    /// Saves `json`, the store as it was at change `change`, unless the
    /// last save already holds it or a later change. Called without the
    /// store's lock: sealing reads the credential store and writing goes to
    /// disk, which held every request's cookies up before.
    fn save(&self, change: u64, json: Vec<u8>) {
        let Some(file) = self.file.lock().unwrap().clone() else {
            return;
        };
        let mut saved = self.saved.lock().unwrap();
        if saved.0 > change || saved.1 == json {
            return;
        }
        if let Err(error) = write_json(&file, &json) {
            tracing::warn!(%error, "could not save the Discord cookies");
            return;
        }
        *saved = (change, json);
    }
}

/// The store's persistent cookies, as JSON.
fn to_json(store: &CookieStore) -> anyhow::Result<Vec<u8>> {
    let mut json = Vec::new();
    cookie_store::serde::json::save(store, &mut json)
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(json)
}

/// Writes the jar beside `file`, readable only by this user, then swaps it in.
fn write(file: &std::path::Path, store: &CookieStore) -> anyhow::Result<()> {
    write_json(file, &to_json(store)?)
}

/// Writes `json`, sealed, as [`write`] does.
fn write_json(file: &std::path::Path, json: &[u8]) -> anyhow::Result<()> {
    let partial = file.with_extension("partial");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut writer = std::io::BufWriter::new(crate::cache::open_in_folder(&options, &partial)?);
    writer.write_all(&seal(json)?)?;
    writer.flush()?;
    drop(writer);
    std::fs::rename(&partial, file)?;
    Ok(())
}

/// The credential store didn't give the key the cookies are sealed with,
/// which says nothing of the file.
#[derive(Debug)]
struct NoKey;

impl std::fmt::Display for NoKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("could not get the key of the Discord cookies")
    }
}

/// How a sealed cookies file starts; then the nonce, then the sealed JSON.
const MAGIC: &[u8; 4] = b"BCK1";

/// The cookies' JSON encrypted with the key the cache's files are, kept in
/// the OS credential store: the file alone says nothing of the device.
#[cfg(not(test))]
fn seal(json: &[u8]) -> anyhow::Result<Vec<u8>> {
    use chacha20poly1305::{
        KeyInit, XChaCha20Poly1305, XNonce,
        aead::{
            Aead,
            rand_core::{OsRng, RngCore},
        },
    };
    let key = crate::token::cache_key()?;
    let cipher = XChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(&key));
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let sealed = cipher
        .encrypt(XNonce::from_slice(&nonce), json)
        .map_err(|_| anyhow::anyhow!("could not encrypt the cookies"))?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&nonce);
    out.extend(sealed);
    Ok(out)
}

/// The JSON [`seal`] sealed, or a file an earlier version kept in the clear.
#[cfg(not(test))]
fn unseal(saved: &[u8]) -> anyhow::Result<Vec<u8>> {
    use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::Aead};
    let Some(rest) = saved.strip_prefix(MAGIC) else {
        return Ok(saved.to_vec());
    };
    if rest.len() < 24 {
        anyhow::bail!("the cookies file is cut short");
    }
    let (nonce, sealed) = rest.split_at(24);
    let key = crate::token::cache_key().map_err(|error| error.context(NoKey))?;
    XChaCha20Poly1305::new(chacha20poly1305::Key::from_slice(&key))
        .decrypt(XNonce::from_slice(nonce), sealed)
        .map_err(|_| anyhow::anyhow!("the cookies file doesn't open with this device's key"))
}

/// Tests keep the cookies in the clear, away from the credential store.
#[cfg(test)]
fn seal(json: &[u8]) -> anyhow::Result<Vec<u8>> {
    Ok(json.to_vec())
}

#[cfg(test)]
fn unseal(saved: &[u8]) -> anyhow::Result<Vec<u8>> {
    Ok(saved.to_vec())
}

impl reqwest::cookie::CookieStore for Jar {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let cookies: Vec<RawCookie<'static>> = headers
            .filter_map(|header| header.to_str().ok())
            .filter_map(|header| RawCookie::parse(header.to_owned()).ok())
            .collect();
        if cookies.is_empty() {
            return;
        }
        let (change, json) = {
            let mut store = self.store.lock().unwrap();
            store.store_response_cookies(cookies.into_iter(), url);
            let change = self
                .changes
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            (change, to_json(&store))
        };
        match json {
            Ok(json) => self.save(change, json),
            Err(error) => tracing::warn!(%error, "could not save the Discord cookies"),
        }
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let store = self.store.lock().unwrap();
        let cookies = store
            .get_request_values(url)
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        if cookies.is_empty() {
            return None;
        }
        HeaderValue::from_str(&cookies).ok()
    }
}

#[cfg(test)]
mod tests {
    use reqwest::cookie::CookieStore as _;

    use super::*;

    #[test]
    fn sends_back_what_the_server_set_where_it_applies() {
        let jar = Jar::default();
        let api = Url::parse("https://discord.com/api/v9/users/@me").unwrap();
        jar.set_cookies(
            &mut [
                HeaderValue::from_static(
                    "__dcfduid=device; Max-Age=31536000; Path=/; Secure; HttpOnly",
                ),
                HeaderValue::from_static("__cf_bm=bot; Path=/; Domain=discord.com; Secure"),
            ]
            .iter(),
            &api,
        );
        let sent = jar.cookies(&api).unwrap();
        let sent = sent.to_str().unwrap();
        assert!(sent.contains("__dcfduid=device"), "{sent}");
        assert!(sent.contains("__cf_bm=bot"), "{sent}");
        // Not to other sites, nor over plain HTTP.
        assert!(
            jar.cookies(&Url::parse("https://example.com/").unwrap())
                .is_none()
        );
        assert!(
            jar.cookies(&Url::parse("http://discord.com/api/v9").unwrap())
                .is_none()
        );
    }

    #[test]
    fn a_key_not_given_is_told_from_a_file_that_does_not_open() {
        let no_key = anyhow::anyhow!("the store is locked").context(NoKey);
        assert!(no_key.is::<NoKey>());
        assert!(!anyhow::anyhow!("cut short").is::<NoKey>());
    }

    #[test]
    fn saves_persistent_cookies_and_loads_them_again() {
        let file =
            std::env::temp_dir().join(format!("backcord-cookies-{}.json", std::process::id()));
        let jar = Jar::default();
        *jar.file.lock().unwrap() = Some(file.clone());
        let api = Url::parse("https://discord.com/api/v9/users/@me").unwrap();
        jar.set_cookies(
            &mut [
                HeaderValue::from_static("__dcfduid=device; Max-Age=31536000; Path=/; Secure"),
                HeaderValue::from_static("session=gone; Path=/; Secure"),
            ]
            .iter(),
            &api,
        );
        let saved = std::fs::read_to_string(&file).unwrap();
        let store =
            cookie_store::serde::json::load(std::io::BufReader::new(saved.as_bytes())).unwrap();
        std::fs::remove_file(&file).unwrap();
        let names: Vec<_> = store
            .get_request_values(&api)
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["__dcfduid"]);
        // The same cookies again change nothing saved: not written again.
        jar.set_cookies(
            &mut [HeaderValue::from_static("session=again; Path=/; Secure")].iter(),
            &api,
        );
        assert!(!file.exists(), "nothing new to save");
        jar.set_cookies(
            &mut [HeaderValue::from_static(
                "__dcfduid=new; Max-Age=31536000; Path=/; Secure",
            )]
            .iter(),
            &api,
        );
        assert!(std::fs::read_to_string(&file).unwrap().contains("new"));
        std::fs::remove_file(&file).unwrap();
    }
}
