//! A file from an HTTPS address for the inspect_tools plug-ins: a picture's own file
//! for Image Compare, a song's words for Spotify Lyrics Status. Only the
//! file is asked for, with no cookie, token or account, and only from the
//! internet (safe_fetch.rs).

/// The file at the address, which must be HTTPS, up to the limit in bytes.
/// A 404 is told apart, for what may well not be there.
pub async fn get(address: String, limit: usize) -> Result<Vec<u8>, String> {
    let mut answer = crate::safe_fetch::ask(&address).await?;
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
