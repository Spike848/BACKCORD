//! A file from an HTTPS address for the inspect_tools plug-ins: a picture's own file
//! for Image Compare, a song's words for Spotify Lyrics Status. Only the
//! file is asked for, with no cookie, token or account, and only from the
//! internet (safe_fetch.rs).

/// The file at the address, which must be HTTPS, up to the limit in bytes.
/// A 404 is told apart, for what may well not be there.
pub async fn get(address: String, limit: usize) -> Result<Vec<u8>, String> {
    let answer = crate::safe_fetch::ask(&address).await?;
    if answer.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(NOT_FOUND.into());
    }
    if !answer.status().is_success() {
        return Err(format!("The site answered {}.", answer.status()));
    }
    read(answer, limit).await.map_err(|unread| match unread {
        Unread::TooLarge => "The file is too large.".into(),
        Unread::Failed(error) => error.without_url().to_string(),
    })
}

/// Why an answer's body wasn't read.
#[derive(Debug)]
pub enum Unread {
    /// It's more than the limit.
    TooLarge,
    Failed(reqwest::Error),
}

/// Without the address, which can hold a key.
impl std::fmt::Display for Unread {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => formatter.write_str("the answer is too large"),
            Self::Failed(error) if error.is_timeout() => formatter.write_str("the answer stopped"),
            Self::Failed(_) => formatter.write_str("the answer broke off"),
        }
    }
}

impl std::error::Error for Unread {}

/// The most read of a service's JSON answer, as [`read`]'s limit: far more
/// than the largest of a music or a media server's.
pub const ANSWER: usize = 8 * 1024 * 1024;

/// The most read of an answer that says why something was refused.
pub const REFUSAL: usize = 64 * 1024;

/// An answer's body, up to `limit` bytes as unpacked: a server that sends
/// more, or without end, is left there rather than kept in memory.
pub async fn read(mut answer: reqwest::Response, limit: usize) -> Result<Vec<u8>, Unread> {
    let mut bytes = Vec::new();
    while let Some(chunk) = answer
        .chunk()
        .await
        .map_err(|error| Unread::Failed(error.without_url()))?
    {
        if bytes.len() + chunk.len() > limit {
            return Err(Unread::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// What [get] says of a 404.
pub const NOT_FOUND: &str = "It isn't there.";

/// For the tests of those that read answers.
#[cfg(test)]
pub(crate) use tests::{endless, ends};

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A request to a server on this computer whose answer, with `status`,
    /// never stops coming.
    pub(crate) async fn endless(status: &'static str) -> reqwest::RequestBuilder {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = socket.read(&mut request).await;
            let head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
            let mut sent = socket.write_all(head.as_bytes()).await;
            while sent.is_ok() {
                sent = socket.write_all(&[b'a'; 4096]).await;
            }
        });
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        client.get(format!("http://{address}/"))
    }

    /// What `reading` such an answer comes to, which it must.
    pub(crate) async fn ends<T>(reading: impl Future<Output = T>) -> T {
        tokio::time::timeout(std::time::Duration::from_secs(20), reading)
            .await
            .expect("it's left at the limit")
    }

    #[tokio::test]
    async fn an_answer_without_end_is_left_at_the_limit() {
        let answer = endless("200 OK").await.send().await.unwrap();
        let read = ends(read(answer, 64 * 1024)).await;
        assert!(matches!(read, Err(Unread::TooLarge)));
    }
}
