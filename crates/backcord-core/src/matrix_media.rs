//! Matrix media downloaded with a size limit. The SDK reads a whole file into
//! memory, however large the server sends it, and the size a message gives
//! is only what its sender says. BACKCORD streams the download instead, giving
//! up past a limit, and keeps the SDK's media cache.

use std::{io::Write, path::Path, time::Duration};

use matrix_sdk::{
    Client,
    media::{MediaFormat, MediaRequestParameters, store::IgnoreMediaRetentionPolicy},
    reqwest,
    ruma::{
        MxcUri,
        api::{Metadata, client::authenticated_media},
        events::room::{EncryptedFile, MediaSource},
    },
};

/// Why media didn't come.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    TooLarge,
    Download,
    Decrypt,
    Write,
}

/// How long a download waits for its next bytes before it's given up.
const STALLED: Duration = Duration::from_secs(30);

/// How long a whole download may take: longer than any does, in place of the
/// client's own limit, which is for the homeserver's short answers and would
/// end a large file's in the middle.
const WHOLE: Duration = Duration::from_secs(24 * 60 * 60);

/// The server BACKCORD's own outgoing media is kept under until it's sent, as
/// the SDK names it.
const LOCAL_SERVER: &str = "send-queue.localhost";

/// `source`'s content, decrypted, from the media cache or the server, unless
/// it's larger than `max` bytes.
pub(crate) async fn content(
    client: &Client,
    source: &MediaSource,
    max: usize,
) -> Result<Vec<u8>, Failed> {
    let request = MediaRequestParameters {
        source: source.clone(),
        format: MediaFormat::File,
    };
    // BACKCORD's own, still sending, is only in the store.
    if local(source) {
        return client
            .media()
            .get_media_content(&request, true)
            .await
            .map_err(|_| Failed::Download);
    }
    if let Ok(store) = client.media_store().lock().await
        && let Ok(Some(content)) = store.get_media_content(&request).await
    {
        return if content.len() <= max {
            Ok(content)
        } else {
            Err(Failed::TooLarge)
        };
    }
    let mut data = Vec::new();
    download(client, uri(source), max as u64, |chunk| {
        data.extend_from_slice(chunk);
        Ok(())
    })
    .await?;
    let content = match source {
        MediaSource::Plain(_) => data,
        MediaSource::Encrypted(file) => {
            let mut content = Vec::with_capacity(data.len());
            decrypt(std::io::Cursor::new(data), file, &mut content)?;
            content
        }
    };
    if let Ok(store) = client.media_store().lock().await {
        let _ = store
            .add_media_content(&request, content.clone(), IgnoreMediaRetentionPolicy::No)
            .await;
    }
    Ok(content)
}

/// Saves `source`, decrypted, to `path`, streaming it to disk, unless it's
/// larger than `max` bytes. Nothing is left at `path` when it fails.
pub(crate) async fn save(
    client: &Client,
    source: &MediaSource,
    max: u64,
    path: &Path,
) -> Result<(), Failed> {
    if local(source) {
        let content = content(client, source, usize::MAX).await?;
        tokio::fs::write(path, content)
            .await
            .map_err(|_| Failed::Write)?;
        crate::saved_files::mark(path);
        return Ok(());
    }
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut downloaded = tempfile::NamedTempFile::new_in(folder).map_err(|_| Failed::Write)?;
    download(client, uri(source), max, |chunk| {
        downloaded.write_all(chunk)
    })
    .await?;
    let path = path.to_owned();
    let folder = folder.to_owned();
    let source = source.clone();
    tokio::task::spawn_blocking(move || {
        let file = match &source {
            MediaSource::Plain(_) => downloaded,
            MediaSource::Encrypted(info) => {
                let mut decrypted =
                    tempfile::NamedTempFile::new_in(&folder).map_err(|_| Failed::Write)?;
                let encrypted = downloaded.reopen().map_err(|_| Failed::Write)?;
                decrypt(std::io::BufReader::new(encrypted), info, &mut decrypted)?;
                decrypted
            }
        };
        file.persist(&path).map_err(|_| Failed::Write)?;
        crate::saved_files::mark(&path);
        Ok(())
    })
    .await
    .map_err(|_| Failed::Write)?
}

fn uri(source: &MediaSource) -> &MxcUri {
    match source {
        MediaSource::Plain(uri) => uri,
        MediaSource::Encrypted(file) => &file.url,
    }
}

fn local(source: &MediaSource) -> bool {
    uri(source)
        .server_name()
        .is_ok_and(|server| server == LOCAL_SERVER)
}

/// Streams `uri`'s bytes, as the server holds them, to `write`, giving up
/// once they pass `max`. The homeserver's authenticated endpoint takes the
/// access token, as the SDK's own downloads do; an older server's takes
/// none.
async fn download(
    client: &Client,
    uri: &MxcUri,
    max: u64,
    write: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<(), Failed> {
    let (server, media) = uri.parts().map_err(|_| Failed::Download)?;
    let authenticated = client.supported_versions().await.is_ok_and(|versions| {
        authenticated_media::get_content::v1::Request::PATH_BUILDER.is_supported(&versions)
    });
    let mut url = client.homeserver();
    {
        let mut path = url.path_segments_mut().map_err(|()| Failed::Download)?;
        path.pop_if_empty();
        if authenticated {
            path.extend(["_matrix", "client", "v1", "media", "download"]);
        } else {
            path.extend(["_matrix", "media", "v3", "download"]);
        }
        path.extend([server.as_str(), media]);
    }
    let mut request = client.http_client().get(url);
    if authenticated && let Some(token) = client.access_token() {
        request = request.bearer_auth(token);
    }
    receive(request, max, STALLED, write).await
}

/// Streams the answer to `request` to `write`, for as long as it keeps
/// coming: `stalled` without any of it, or `max` bytes passed, end it.
async fn receive(
    request: reqwest::RequestBuilder,
    max: u64,
    stalled: Duration,
    mut write: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<(), Failed> {
    let mut response = tokio::time::timeout(stalled, request.timeout(WHOLE).send())
        .await
        .map_err(|_| Failed::Download)?
        .and_then(|response| response.error_for_status())
        .map_err(|_| Failed::Download)?;
    if response.content_length().is_some_and(|length| length > max) {
        return Err(Failed::TooLarge);
    }
    let mut received = 0u64;
    while let Some(chunk) = tokio::time::timeout(stalled, response.chunk())
        .await
        .map_err(|_| Failed::Download)?
        .map_err(|_| Failed::Download)?
    {
        received += chunk.len() as u64;
        if received > max {
            return Err(Failed::TooLarge);
        }
        write(&chunk).map_err(|_| Failed::Write)?;
    }
    Ok(())
}

/// Decrypts an encrypted attachment into `out`, checking it against the hash
/// its message gives.
fn decrypt(
    mut encrypted: impl std::io::Read,
    file: &EncryptedFile,
    out: &mut impl Write,
) -> Result<(), Failed> {
    let mut decryptor =
        matrix_sdk_crypto::AttachmentDecryptor::new(&mut encrypted, file.clone().into())
            .map_err(|_| Failed::Decrypt)?;
    std::io::copy(&mut decryptor, out).map_err(|_| Failed::Decrypt)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// A request to a server that sends four bytes, `apart` from each other,
    /// from a client whose own limit is 300 ms.
    async fn slow(apart: Duration) -> reqwest::RequestBuilder {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = [0; 4096];
            let _ = stream.read(&mut head).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n")
                .await;
            for byte in b"file" {
                tokio::time::sleep(apart).await;
                let _ = stream.write_all(&[*byte]).await;
            }
        });
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(300))
            .build()
            .unwrap()
            .get(address)
    }

    #[tokio::test]
    async fn a_download_lasts_as_long_as_it_keeps_coming() {
        let mut data = Vec::new();
        let slow_file = slow(Duration::from_millis(150)).await;
        let got = receive(slow_file, 10, Duration::from_secs(5), |chunk| {
            data.extend_from_slice(chunk);
            Ok(())
        })
        .await;
        assert_eq!(got, Ok(()));
        assert_eq!(data, b"file", "past the client's own limit");

        let stopped = slow(Duration::from_secs(5)).await;
        let got = receive(stopped, 10, Duration::from_millis(100), |_| Ok(())).await;
        assert_eq!(got, Err(Failed::Download), "nothing comes any more");
    }
}
