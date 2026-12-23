//! Plug-in from URL, in Plugins: a custom plug-in's file downloaded from
//! an HTTPS address the person gives, to show them before it's installed.
//! Only the file is asked for, with no cookie or account, and only from
//! the internet (`safe_fetch.rs`): what plug-ins show of a stranger's link
//! comes through here too.

/// The largest file taken.
pub const LIMIT: usize = 2 * 1024 * 1024;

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

/// A failed download in plain words; what the library says goes to the log.
fn unreachable_site(error: reqwest::Error) -> String {
    tracing::warn!(error = %error.without_url(), "a download failed");
    "Can't reach the site. Check the address and your connection, then try again.".into()
}

/// What a site's `status` in place of the file means for the person.
fn refused(status: u16) -> &'static str {
    match status {
        404 | 410 => "There's no file at that address. Check it, then try again.",
        401 | 403 => "The site doesn't let anyone download that file.",
        429 => "The site is limiting requests from this network. Try again later.",
        _ => "The site is having problems. Try again later.",
    }
}

/// The file at `address`, which must be HTTPS, up to [`LIMIT`].
pub async fn get(address: String) -> Result<Vec<u8>, String> {
    get_up_to(address, LIMIT).await
}

/// The file at `address`, which must be HTTPS, up to `limit` bytes.
pub async fn get_up_to(address: String, limit: usize) -> Result<Vec<u8>, String> {
    let url = crate::safe_fetch::checked(&address)?;
    let mut answer = crate::safe_fetch::files()?
        .get(url)
        .send()
        .await
        .map_err(unreachable_site)?;
    if !answer.status().is_success() {
        tracing::warn!(status = %answer.status(), "a site didn't give the file asked for");
        return Err(refused(answer.status().as_u16()).into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(unreachable_site)? {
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
    fn a_site_that_refuses_says_what_to_do_without_its_number() {
        assert!(refused(404).contains("no file at that address"));
        assert!(refused(403).contains("doesn't let"));
        assert!(refused(429).contains("Try again later"));
        for status in [401, 404, 429, 500, 503] {
            assert!(!refused(status).contains(char::is_numeric));
        }
    }

    #[test]
    fn github_pages_become_their_raw_files() {
        assert_eq!(
            raw_address("https://github.com/me/plug/blob/main/main.lua"),
            "https://raw.githubusercontent.com/me/plug/main/main.lua"
        );
        assert_eq!(raw_address(" https://x.io/a.lua "), "https://x.io/a.lua");
    }
}
