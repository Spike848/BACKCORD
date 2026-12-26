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

/// An answer's body, up to `limit` bytes as unpacked: a server that sends
/// more, or without end, is left there rather than kept in memory.
pub async fn read(mut answer: reqwest::Response, limit: usize) -> Result<Vec<u8>, Unread> {
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(Unread::Failed)? {
        if bytes.len() + chunk.len() > limit {
            return Err(Unread::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// What [get] says of a 404.
pub const NOT_FOUND: &str = "It isn't there.";

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A server on this computer that never stops sending: its answer.
    async fn endless() -> reqwest::Response {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = socket.read(&mut request).await;
            let head = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
            let mut sent = socket.write_all(head).await;
            while sent.is_ok() {
                sent = socket.write_all(&[b'a'; 4096]).await;
            }
        });
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let asked = client.get(format!("http://{address}/"));
        asked.send().await.unwrap()
    }

    #[tokio::test]
    async fn an_answer_without_end_is_left_at_the_limit() {
        let read = read(endless().await, 64 * 1024);
        let read = tokio::time::timeout(std::time::Duration::from_secs(20), read).await;
        assert!(matches!(read, Ok(Err(Unread::TooLarge))));
    }
}
