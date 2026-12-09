//! Plug-in from URL, in Plugins: a custom plug-in's file downloaded from
//! an HTTPS address the person gives, to show them before it's installed.
//! Only the file is asked for, with no cookie or account; the request goes
//! through Security's proxy and encrypted DNS (`net::configure`).

use std::{sync::OnceLock, time::Duration};

use reqwest::Client;

/// The largest file taken.
pub const LIMIT: usize = 2 * 1024 * 1024;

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

/// A GitHub page's address as its raw file's: `github.com/u/r/blob/b/f`
/// as `raw.githubusercontent.com/u/r/b/f`; any other as it is.
pub fn raw_address(address: &str) -> String {
    let address = address.trim();
    if let Some(rest) = address.strip_prefix("https://github.com/")
        && let Some((repo, path)) = rest.split_once("/blob/")
    {
        return format!("https://raw.githubusercontent.com/{repo}/{path}");
    }
    address.to_owned()
}

/// The file at `address`, which must be HTTPS, up to [`LIMIT`].
pub async fn get(address: String) -> Result<Vec<u8>, String> {
    get_up_to(address, LIMIT).await
}

/// The file at `address`, which must be HTTPS, up to `limit` bytes.
pub async fn get_up_to(address: String, limit: usize) -> Result<Vec<u8>, String> {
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
            return Err(format!(
                "The file is larger than {} MB.",
                limit / (1024 * 1024)
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_pages_become_their_raw_files() {
        assert_eq!(
            raw_address("https://github.com/me/plug/blob/main/main.lua"),
            "https://raw.githubusercontent.com/me/plug/main/main.lua"
        );
        assert_eq!(raw_address(" https://x.io/a.lua "), "https://x.io/a.lua");
    }
}
