//! Files from outside Discord that BACKCORD plays, such as a YouTube video's
//! stream: asked for without Discord's cookies, token or headers, through
//! the proxy and encrypted DNS that Security sets.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use reqwest::{Client, header};

use crate::api::{FilePart, file_part, range};

/// Nothing arriving for this long ends a download.
const STALL: Duration = Duration::from_secs(30);

/// A client for the web outside Discord. Cheap to clone: its connections are
/// shared.
#[derive(Clone)]
pub struct Web {
    http: Client,
}

impl Web {
    pub fn new() -> Result<Self> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let http = crate::net::configure(Client::builder())
            .connect_timeout(Duration::from_secs(15))
            .build()
            .context("could not set up HTTPS")?;
        Ok(Self { http })
    }

    /// A file's bytes from `from`, up to `to` when given, as
    /// [`crate::api::Api::download_part`] asks Discord for them. Refuses a
    /// file over `limit` bytes.
    pub async fn download_part(
        &self,
        url: &str,
        from: u64,
        to: Option<u64>,
        limit: u64,
    ) -> Result<
        FilePart<
            impl futures_util::Stream<Item = Result<impl std::ops::Deref<Target = [u8]> + Send + use<>>>
            + Send
            + Unpin
            + use<>,
        >,
    > {
        let request = self
            .http
            .get(url)
            .header(header::RANGE, range(from, to))
            .header(header::ACCEPT_ENCODING, "identity");
        let response = tokio::time::timeout(STALL, request.send())
            .await
            .map_err(|_| anyhow!("the server didn't answer"))?
            .context("could not reach the server")?;
        if !response.status().is_success() {
            bail!("the server refused the file: {}", response.status());
        }
        file_part(response, limit, STALL)
    }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn a_part_is_asked_for_with_a_range_and_nothing_of_discords() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut read = vec![];
            while !read.windows(4).any(|end| end == b"\r\n\r\n") {
                let mut chunk = [0; 4096];
                let got = socket.read(&mut chunk).await.unwrap();
                read.extend_from_slice(&chunk[..got]);
            }
            socket
                .write_all(
                    b"HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 4-7/10\r\n\
                      content-length: 4\r\nconnection: close\r\n\r\nabcd",
                )
                .await
                .unwrap();
            String::from_utf8(read).unwrap().to_lowercase()
        });
        let part = super::Web::new()
            .unwrap()
            .download_part(&format!("http://{address}/video"), 4, Some(8), 100)
            .await
            .unwrap();
        assert_eq!((part.start, part.size), (4, Some(10)));
        let bytes: Vec<u8> = part
            .chunks
            .map(|chunk| chunk.unwrap().to_vec())
            .concat()
            .await;
        assert_eq!(bytes, b"abcd");
        let asked = server.await.unwrap();
        assert!(asked.contains("range: bytes=4-7"), "{asked}");
        assert!(
            !asked.contains("authorization") && !asked.contains("cookie"),
            "{asked}"
        );
    }
}
