//! A file from an HTTPS address for the mq5 plug-ins: a picture's own file
//! for Image Compare, a song's words for Spotify Lyrics Status. Only the
//! file is asked for, with no cookie, token or account; the request goes
//! through Security's proxy and encrypted DNS (net::configure).

use std::{sync::OnceLock, time::Duration};

use reqwest::Client;

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            crate::net::configure(Client::builder())
                .user_agent("BACKCORD")
                .timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::limited(5))
                .build()
                .ok()
        })
        .as_ref()
}

/// The file at the address, which must be HTTPS, up to the limit in bytes.
/// A 404 is told apart, for what may well not be there.
pub async fn get(address: String, limit: usize) -> Result<Vec<u8>, String> {
    let url = url::Url::parse(&address).map_err(|_| "That isn't a web address.".to_owned())?;
    if url.scheme() != "https" {
        return Err("Only https:// addresses are taken.".into());
    }
    let client = client().ok_or("BACKCORD couldn't make its web client.")?;
    let mut answer = client
        .get(url)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    if answer.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(NOT_FOUND.into());
    }
    if !answer.status().is_success() {
        return Err(format!("The site answered {}.", answer.status()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = answer
        .chunk()
        .await
        .map_err(|error| error.without_url().to_string())?
    {
        if bytes.len() + chunk.len() > limit {
            return Err("The file is too large.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// What [get] says of a 404.
pub const NOT_FOUND: &str = "It isn't there.";
