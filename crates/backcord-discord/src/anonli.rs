//! Anon.li Drop, in Settings › Security: a file too large for Discord, or
//! one Discord shouldn't see, goes to Anon.li encrypted end to end, and its
//! link goes in the message. The file and its name are encrypted here with
//! AES-256-GCM under a random key, in chunks of 50 MiB each with its own
//! nonce; the key goes only in the link's fragment (after `#`), which
//! browsers don't send, so Anon.li holds only what it can't read. It needs
//! the person's own API key (`ak_…`), sent in a header and kept out of
//! the logs and of what a failure says. Requests go through Security's
//! proxy and encrypted DNS (`net::configure`); redirects are refused, and
//! the chunks go only to Cloudflare R2 addresses.

use std::{path::Path, sync::OnceLock, time::Duration};

use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, rand_core::RngCore},
};
use base64::Engine;
use reqwest::Client;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

const API: &str = "https://anon.li/api/v1";
const SHARE: &str = "https://anon.li/d";
/// The nonce index a name is encrypted under, apart from the chunks'.
const NAME_INDEX: u32 = 0xFFFF_FFFF;
pub const CHUNK: u64 = 50 * 1024 * 1024;
/// Anon.li's largest file.
pub const LARGEST: u64 = 250 * 1024 * 1024 * 1024;
const API_TIMEOUT: Duration = Duration::from_secs(30);
const CHUNK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The days a drop may last, as Settings offers them.
pub const EXPIRY_DAYS: [u8; 4] = [1, 3, 7, 30];

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            crate::net::configure(Client::builder())
                .user_agent("BACKCORD")
                .connect_timeout(API_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

/// Whether `key` looks like an Anon.li API key.
pub fn valid_key(key: &str) -> bool {
    let key = key.trim();
    key.starts_with("ak_") && key.len() <= 256 && key.len() > 3
}

/// The nonce of chunk `index`: the base's first 8 bytes, then the index.
fn chunk_nonce(base: &[u8; 12], index: u32) -> [u8; 12] {
    let mut nonce = [0; 12];
    nonce[..8].copy_from_slice(&base[..8]);
    nonce[8..].copy_from_slice(&index.to_be_bytes());
    nonce
}

fn encrypt(key: &[u8; 32], nonce: &[u8; 12], data: &[u8]) -> Vec<u8> {
    Aes256Gcm::new(key.into())
        .encrypt(Nonce::from_slice(nonce), data)
        .unwrap_or_default()
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// What Anon.li answered, its `data` when it wraps it in one.
fn data(answer: &Value) -> &Value {
    answer
        .get("data")
        .filter(|data| data.is_object())
        .unwrap_or(answer)
}

/// Why Anon.li said no, in its words when it gives them.
fn why(answer: &Value, status: reqwest::StatusCode) -> String {
    [
        answer.pointer("/error/message"),
        answer.get("error"),
        answer.get("message"),
        answer.pointer("/data/error"),
        answer.pointer("/data/message"),
    ]
    .into_iter()
    .flatten()
    .find_map(Value::as_str)
    .map(|why| why.chars().take(300).collect())
    .unwrap_or_else(|| format!("Anon.li said no (HTTP {}).", status.as_u16()))
}

async fn call(method: reqwest::Method, url: &str, key: &str, body: Value) -> Result<Value, String> {
    let client = client().ok_or("BACKCORD couldn't reach Anon.li.")?;
    let response = client
        .request(method, url)
        .bearer_auth(key)
        .timeout(API_TIMEOUT)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|_| "BACKCORD couldn't reach Anon.li. Check your connection.".to_owned())?;
    let status = response.status();
    let bytes = crate::file_fetch::read(response, 16 * 1024 * 1024)
        .await
        .map_err(|unread| match unread {
            crate::file_fetch::Unread::TooLarge => "Anon.li's answer was too large.".to_owned(),
            crate::file_fetch::Unread::Failed(_) => "Anon.li's answer didn't come.".to_owned(),
        })?;
    let answer: Value = if bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&bytes)
            .map_err(|_| "Anon.li's answer couldn't be read.".to_owned())?
    };
    if status.is_success() {
        Ok(answer)
    } else {
        Err(why(&answer, status))
    }
}

/// A chunk's address, only an https one at Cloudflare R2 with no login.
fn upload_address(value: &Value) -> Option<String> {
    let url = reqwest::Url::parse(value.as_str()?).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str()?.ends_with(".r2.cloudflarestorage.com"))
    .then(|| url.to_string())
}

/// A file's MIME type, by its extension, as far as it matters for a
/// download.
fn mime(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase());
    match extension.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("ogg") => "audio/ogg",
        Some("pdf") => "application/pdf",
        Some("zip") => "application/zip",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

/// Uploads the file at `path`, as `name`, as a drop lasting `days`,
/// downloaded at most `most` times (0 for no limit): its link, the key in its
/// fragment.
pub async fn upload(
    key: &str,
    path: &Path,
    name: &str,
    days: u8,
    most: u32,
) -> Result<String, String> {
    let key = key.trim();
    if !valid_key(key) {
        return Err("The Anon.li API key isn't valid: it starts with ak_.".into());
    }
    if name.is_empty() {
        return Err("BACKCORD couldn't read the file.".into());
    }
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|_| format!("BACKCORD couldn't read {name}."))?;
    let size = file
        .metadata()
        .await
        .map_err(|_| format!("BACKCORD couldn't read {name}."))?
        .len();
    if size == 0 || size > LARGEST {
        return Err(format!(
            "{name} must be between 1 byte and 250 GiB for Anon.li."
        ));
    }
    let mut secret = [0; 32];
    let mut drop_nonce = [0; 12];
    let mut file_nonce = [0; 12];
    aes_gcm::aead::OsRng.fill_bytes(&mut secret);
    aes_gcm::aead::OsRng.fill_bytes(&mut drop_nonce);
    aes_gcm::aead::OsRng.fill_bytes(&mut file_nonce);
    let chunk = size.min(CHUNK);
    let chunks = size.div_ceil(chunk);
    let encrypted_name = b64(&encrypt(
        &secret,
        &chunk_nonce(&file_nonce, NAME_INDEX),
        name.as_bytes(),
    ));
    let encrypted_title = b64(&encrypt(
        &secret,
        &chunk_nonce(&drop_nonce, NAME_INDEX),
        name.as_bytes(),
    ));
    if encrypted_name.len() > 2048 {
        return Err("The file's name is too long for Anon.li.".into());
    }
    let mut create = json!({
        "iv": b64(&drop_nonce),
        "fileCount": 1,
        "expiry": days.clamp(1, 30),
    });
    if encrypted_title.len() <= 1024 {
        create["encryptedTitle"] = json!(encrypted_title);
    }
    if most > 0 {
        create["maxDownloads"] = json!(most.min(1_000_000));
    }
    let drop = call(reqwest::Method::POST, &format!("{API}/drop"), key, create).await?;
    let drop_id = ["drop_id", "dropId", "id"]
        .iter()
        .find_map(|field| data(&drop).get(*field).and_then(Value::as_str))
        .map(str::to_owned)
        .ok_or("Anon.li didn't give the drop's id.")?;
    let result = upload_file(
        key,
        &drop_id,
        &mut file,
        name,
        size,
        chunk,
        chunks,
        &secret,
        &file_nonce,
        &encrypted_name,
    )
    .await;
    match result {
        Ok(()) => Ok(format!("{SHARE}/{drop_id}#{}", b64(&secret))),
        Err((why, file)) => {
            // What was made goes again, as far as Anon.li lets it.
            let address = match &file {
                Some((file_id, _)) => format!("{API}/drop/{drop_id}/file/{file_id}"),
                None => format!("{API}/drop/{drop_id}"),
            };
            let body = file.map_or(json!({}), |(_, upload)| json!({ "s3UploadId": upload }));
            let _ = call(reqwest::Method::DELETE, &address, key, body).await;
            Err(why)
        }
    }
}

/// The file's part of [`upload`]: announced, its chunks encrypted and put,
/// and the drop finished. A failure says why, with the file's id and
/// upload id once Anon.li gave them.
#[allow(
    clippy::too_many_arguments,
    reason = "the upload's parts, each needed once"
)]
async fn upload_file(
    key: &str,
    drop_id: &str,
    file: &mut tokio::fs::File,
    name: &str,
    size: u64,
    chunk: u64,
    chunks: u64,
    secret: &[u8; 32],
    file_nonce: &[u8; 12],
    encrypted_name: &str,
) -> Result<(), (String, Option<(String, String)>)> {
    let announced = call(
        reqwest::Method::POST,
        &format!("{API}/drop/{drop_id}/file"),
        key,
        json!({
            "size": size + chunks * 16,
            "encryptedName": encrypted_name,
            "iv": b64(file_nonce),
            "mimeType": mime(name),
            "chunkCount": chunks,
            "chunkSize": chunk,
        }),
    )
    .await
    .map_err(|why| (why, None))?;
    let announced = data(&announced);
    let file_id = announced
        .get("fileId")
        .or_else(|| announced.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let upload_id = announced
        .get("s3UploadId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let (Some(file_id), Some(upload_id)) = (file_id, upload_id) else {
        return Err((
            "Anon.li's answer for the file couldn't be read.".into(),
            None,
        ));
    };
    let made = Some((file_id.clone(), upload_id.clone()));
    let addresses: Option<Vec<String>> = (1..=chunks)
        .map(|part| upload_address(announced.pointer(&format!("/uploadUrls/{part}"))?))
        .collect();
    let Some(addresses) = addresses else {
        return Err((
            "Anon.li gave addresses BACKCORD doesn't upload to.".into(),
            made,
        ));
    };
    let client = client().ok_or(("BACKCORD couldn't reach Anon.li.".to_owned(), made.clone()))?;
    let mut etags = Vec::with_capacity(addresses.len());
    for (index, address) in addresses.iter().enumerate() {
        let length = chunk.min(size - index as u64 * chunk);
        let mut plain = vec![0; usize::try_from(length).unwrap_or(0)];
        file.read_exact(&mut plain)
            .await
            .map_err(|_| (format!("BACKCORD couldn't read {name}."), made.clone()))?;
        let sealed = encrypt(secret, &chunk_nonce(file_nonce, index as u32), &plain);
        drop(plain);
        let response = client
            .put(address)
            .timeout(CHUNK_TIMEOUT)
            .body(sealed)
            .send()
            .await
            .map_err(|_| {
                (
                    "The upload to Anon.li stopped. Check your connection.".to_owned(),
                    made.clone(),
                )
            })?;
        if !response.status().is_success() {
            return Err((
                format!(
                    "Anon.li's storage said no (HTTP {}).",
                    response.status().as_u16()
                ),
                made,
            ));
        }
        let etag = response
            .headers()
            .get("ETag")
            .and_then(|etag| etag.to_str().ok())
            .map(str::to_owned)
            .ok_or((
                "Anon.li's storage didn't confirm a part.".to_owned(),
                made.clone(),
            ))?;
        etags.push(json!({ "chunkIndex": index, "etag": etag }));
    }
    let finish = json!({ "files": [{ "fileId": file_id, "chunks": etags }] });
    let address = format!("{API}/drop/{drop_id}?action=finish");
    let mut last = String::new();
    for _ in 0..2 {
        match call(reqwest::Method::PATCH, &address, key, finish.clone()).await {
            Ok(_) => return Ok(()),
            Err(why) => last = why,
        }
    }
    Err((last, made))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_and_names_are_sealed_with_their_own_nonces() {
        let base = [7; 12];
        assert_eq!(&chunk_nonce(&base, 1)[8..], &[0, 0, 0, 1]);
        assert_eq!(&chunk_nonce(&base, NAME_INDEX)[8..], &[0xFF; 4]);
        let key = [1; 32];
        let sealed = encrypt(&key, &chunk_nonce(&base, 0), b"hello");
        assert_eq!(sealed.len(), 5 + 16);
        let opened = Aes256Gcm::new((&key).into())
            .decrypt(Nonce::from_slice(&chunk_nonce(&base, 0)), sealed.as_slice())
            .unwrap();
        assert_eq!(opened, b"hello");
    }

    #[test]
    fn only_r2_addresses_and_ak_keys_are_taken() {
        assert!(upload_address(&json!("https://a.b.r2.cloudflarestorage.com/x?sig=1")).is_some());
        assert!(upload_address(&json!("http://a.r2.cloudflarestorage.com/x")).is_none());
        assert!(upload_address(&json!("https://evil.example/x")).is_none());
        assert!(upload_address(&json!("https://u:p@a.r2.cloudflarestorage.com/")).is_none());
        assert!(valid_key("ak_123"));
        assert!(!valid_key("123"));
    }
}
