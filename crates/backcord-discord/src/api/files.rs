//! Uploading files and downloading them, each going on from where it broke
//! off.

use super::*;

/// A file uploaded to Discord's storage, ready to attach to a message.
#[derive(Clone, Debug)]
pub struct Upload {
    pub filename: String,
    pub uploaded_filename: String,
    /// Its description, the alt text Discord's client sends with a file.
    pub description: Option<String>,
    /// A voice message's recording, which its attachment describes.
    pub voice: Option<VoiceClip>,
}

/// A file to send with a message: its name, its contents, and its
/// description (alt text), which Discord's client names in the message's
/// `attachments` beside the upload.
#[derive(Clone, Debug, Default)]
pub struct NewFile {
    pub name: String,
    pub data: crate::upload_progress::Contents,
    pub description: Option<String>,
}

/// A file that went to the storage, and how many bytes it has.
pub(crate) type Went = (Upload, u64);

/// The files of one message that went already, kept between its tries: a try
/// that fails, on one file or on the message itself, doesn't send the others
/// again. Whatever no message took is deleted once this is let go of.
pub struct Kept {
    api: std::sync::Arc<Api>,
    files: std::sync::Mutex<Vec<KeptFile>>,
}

/// One of a message's files, by its place among them.
#[derive(Default)]
struct KeptFile {
    /// What it was made from: see [`Kept::has`].
    made: String,
    went: Option<Went>,
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kept").finish_non_exhaustive()
    }
}

impl Kept {
    pub(crate) fn new(api: std::sync::Arc<Api>) -> Self {
        Self {
            api,
            files: std::sync::Mutex::default(),
        }
    }

    fn files(&self) -> std::sync::MutexGuard<'_, Vec<KeptFile>> {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether the message's file `at` went already as `made` says it is
    /// now: the file as it stands and the settings that change what goes.
    /// One that went otherwise is deleted, to go again.
    pub fn has(&self, at: usize, made: &str) -> bool {
        let stale = {
            let mut files = self.files();
            if files.len() <= at {
                files.resize_with(at + 1, KeptFile::default);
            }
            let file = &mut files[at];
            if file.made == made {
                return file.went.is_some();
            }
            made.clone_into(&mut file.made);
            file.went.take()
        };
        discard_apart(
            &self.api,
            stale.into_iter().map(|(upload, _)| upload).collect(),
        );
        false
    }

    /// Whether any file went already.
    pub fn any(&self) -> bool {
        self.files().iter().any(|file| file.went.is_some())
    }

    /// The files that went, each at its place.
    pub(crate) fn went(&self) -> Vec<Option<Went>> {
        self.files().iter().map(|file| file.went.clone()).collect()
    }

    /// Keeps what a try that failed left, each at its place.
    pub(crate) fn keep(&self, went: Vec<Option<Went>>) {
        let mut files = self.files();
        if files.len() < went.len() {
            files.resize_with(went.len(), KeptFile::default);
        }
        for (file, went) in files.iter_mut().zip(went) {
            file.went = went;
        }
    }

    /// The message took them: they're no longer this one's to delete.
    pub(crate) fn taken(&self) {
        for file in self.files().iter_mut() {
            file.went = None;
        }
    }

    /// Deletes them, for the message to go with fresh ones or not at all.
    pub fn let_go(&self) {
        let went = self
            .files()
            .iter_mut()
            .filter_map(|file| file.went.take())
            .map(|(upload, _)| upload)
            .collect();
        discard_apart(&self.api, went);
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// Deletes uploads no message took, on their own: why a message didn't go is
/// told without waiting for it, which on a dead line took as long as each
/// deletion took to fail.
pub(crate) fn discard_apart(api: &std::sync::Arc<Api>, uploads: Vec<Upload>) {
    if uploads.is_empty() {
        return;
    }
    // None as BACKCORD ends: Discord deletes what no message took by itself.
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let api = std::sync::Arc::clone(api);
    runtime.spawn(async move {
        futures_util::future::join_all(uploads.iter().map(|upload| api.discard(upload))).await;
    });
}

const MIB: u64 = 1024 * 1024;

/// The largest file this account may send, in bytes: by its Nitro, as
/// [`crate::service::Account::premium_type`], or in a server boosted to
/// `premium_tier` 2 or 3, by the server's, whichever allows more. These are
/// Discord's limits since August 2026. Its client's own constant without
/// Nitro is still 10 MiB, but the client raises every limit to at least
/// 20 MiB before checking a file or naming the limit.
pub fn upload_limit(premium_type: u8, premium_tier: Option<u8>) -> u64 {
    let own = match premium_type {
        2 => 500 * MIB,
        1 | 3 => 50 * MIB,
        _ => 20 * MIB,
    };
    let boosted = match premium_tier {
        Some(3) => 100 * MIB,
        Some(2) => 50 * MIB,
        _ => 0,
    };
    own.max(boosted)
}

/// Part of a file from [`Api::download_part`], its bytes as they arrive.
pub struct FilePart<S> {
    /// Where its bytes start in the file: 0 when the server sent the whole
    /// file in place of the part asked for.
    pub start: u64,
    /// The whole file's size, when the server says.
    pub size: Option<u64>,
    pub chunks: S,
}

/// A `Content-Range` header's first byte and the file's whole size, when it
/// gives one: `bytes 100-199/1000` or `bytes 100-199/*`.
fn content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let (range, size) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    let size = match size.trim() {
        "*" => None,
        size => Some(size.parse().ok()?),
    };
    Some((start, size))
}

/// How many times in a row a download into a file that broke off goes on
/// from where it was, after 1, 2, 4 and 8 seconds. It started over from
/// nothing, only once the person asked again, however little was missing.
const CONTINUES: u32 = 4;
#[cfg(not(test))]
const CONTINUE_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
#[cfg(test)]
const CONTINUE_WAIT: std::time::Duration = std::time::Duration::from_millis(10);
/// How much must come between two breaks for the count to start over.
const FURTHER: u64 = 1024 * 1024;

/// What tells a file apart from a later one at its address, for `If-Range`:
/// its strong `ETag`, or else when it was last changed.
fn version(headers: &header::HeaderMap) -> Option<header::HeaderValue> {
    headers
        .get(header::ETAG)
        .filter(|tag| tag.as_bytes().starts_with(b"\""))
        .or_else(|| headers.get(header::LAST_MODIFIED))
        .cloned()
}

/// Whether a request's connection broke before any answer came. One never
/// connected isn't: that has its own tries.
pub(super) fn broke(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<reqwest::Error>()
        .is_some_and(|error| error.is_request() && !error.is_connect() && !error.is_timeout())
}

impl Api {
    /// The client to send files with now. A ping waits behind the file's own
    /// bytes, and a storage says nothing until it has them all: on a slow or
    /// lossy line the ten seconds other requests give it cut the file off,
    /// which then went again from its start.
    fn uploading(&self) -> Result<Client> {
        if let Some(uploads) = self.uploads.get() {
            return Ok(uploads.now());
        }
        let bot = crate::botlogin::is_bot(&self.token());
        let made = crate::fresh_http::FreshHttp::new(move || {
            connecting(bot)
                .http2_keep_alive_timeout(crate::upload_progress::STALL)
                .build()
                .context("could not set up HTTPS")
        })?;
        Ok(self.uploads.get_or_init(|| made).now())
    }

    /// Uploads a file to Discord's storage, as the official client does
    /// before sending a message with it.
    pub async fn upload(
        &self,
        channel: &str,
        filename: &str,
        data: impl Into<crate::upload_progress::Contents>,
        progress: Option<&std::sync::Arc<crate::upload_progress::Progress>>,
    ) -> Result<Upload> {
        let contents = data.into();
        let length = contents.length();
        let path = format!("/channels/{channel}/attachments");
        let body = json!({"files": [{
            "id": "0",
            "filename": filename,
            "file_size": length,
            "is_clip": false,
        }]});
        let answer = self
            .json(with_json(self.request(Method::POST, &path), &body))
            .await?;
        let target = &answer["attachments"][0];
        let (Some(url), Some(uploaded_filename)) = (
            target["upload_url"].as_str(),
            target["upload_filename"].as_str(),
        ) else {
            use crate::changes::Shape;
            crate::changes::broken(
                "/channels/:x/attachments",
                target,
                &[
                    ("upload_url", Shape::Text),
                    ("upload_filename", Shape::Text),
                ],
            );
            bail!("could not understand Discord's answer");
        };
        if let Some(progress) = progress {
            progress.prepared(length);
        }
        let body = crate::upload_progress::Counted::new(contents, progress.cloned());
        let stalled = crate::upload_progress::stalled(
            body.given(),
            length,
            crate::upload_progress::STALL,
            crate::upload_progress::ANSWER,
        );
        // The upload URL is signed, so it takes no login.
        let sending = self
            .uploading()?
            .put(url)
            .header(header::CONTENT_LENGTH, length)
            .body(reqwest::Body::wrap(body))
            .send();
        // However long a file takes, as long as its bytes go.
        let response = tokio::select! {
            response = sending => response.context("Can't reach Discord's file storage.")?,
            () = stalled => {
                return Err(anyhow::Error::new(Stalled)
                    .context("Can't reach Discord's file storage."));
            }
        };
        if !response.status().is_success() {
            let status = response.status();
            return Err(anyhow::Error::new(Refused(status))
                .context(format!("Discord's file storage answered {status}.")));
        }
        Ok(Upload {
            filename: filename.to_owned(),
            uploaded_filename: uploaded_filename.to_owned(),
            description: None,
            voice: None,
        })
    }

    /// Uploads a message's files all at once, as Discord's client does,
    /// counted into `progress`: those that `went` before, by their place,
    /// don't go again. The uploads, in the files' order, or why one didn't
    /// go with those that did.
    ///
    /// One refused for good stops the others where they are, as the message
    /// won't go. After a passing failure the others go on to their end when
    /// `keeps`: the next try then has them.
    pub(crate) async fn upload_all(
        &self,
        channel: &str,
        files: Vec<(String, crate::upload_progress::Contents)>,
        mut went: Vec<Option<Went>>,
        keeps: bool,
        progress: Option<&std::sync::Arc<crate::upload_progress::Progress>>,
    ) -> Result<Vec<Went>, (anyhow::Error, Vec<Option<Went>>)> {
        use futures_util::StreamExt as _;
        went.resize_with(files.len(), || None);
        if let Some(progress) = progress {
            progress.restart();
            for (_, bytes) in went.iter().flatten() {
                progress.kept(*bytes);
            }
        }
        let mut going = futures_util::stream::FuturesUnordered::new();
        for (at, (name, contents)) in files.into_iter().enumerate() {
            if went[at].is_some() {
                continue;
            }
            going.push(async move {
                let bytes = contents.length();
                let sent = self.upload(channel, &name, contents, progress).await;
                (at, bytes, sent)
            });
        }
        // The first file's, in their order, of the failures that may pass.
        let mut failed: Option<(usize, anyhow::Error)> = None;
        while let Some((at, bytes, sent)) = going.next().await {
            match sent {
                Ok(upload) => went[at] = Some((upload, bytes)),
                Err(error) => {
                    let passes = may_work_later(&error) || slow_down(&error).is_some();
                    if !keeps || !passes {
                        return Err((error, went));
                    }
                    if failed.as_ref().is_none_or(|(first, _)| at < *first) {
                        failed = Some((at, error));
                    }
                }
            }
        }
        match failed {
            Some((_, error)) => Err((error, went)),
            None => Ok(went.into_iter().flatten().collect()),
        }
    }

    /// Removes an uploaded file that no message used.
    pub async fn discard(&self, upload: &Upload) -> Result<()> {
        let name: Vec<_> = upload.uploaded_filename.split('/').map(encode).collect();
        let path = format!("/attachments/{}", name.join("/"));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Downloads a file from Discord's CDN or media proxy, or the test
    /// server, refusing anything over `limit` bytes. It waits its turn among
    /// [`DOWNLOADS`].
    pub async fn download(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        allowed(url)?;
        let _turn = self.downloads.acquire().await?;
        self.read_file(url, limit).await
    }

    /// Downloads a file as [`Self::download`] does, handing `coming` all
    /// that came of it so far as each part arrives, so a moving picture's
    /// first frame can show before the rest is in, and how long the whole
    /// is when the server told.
    pub async fn download_coming(
        &self,
        url: &str,
        limit: usize,
        coming: &mut (dyn FnMut(&[u8], Option<u64>) + Send),
    ) -> Result<Vec<u8>> {
        allowed(url)?;
        let _turn = self.downloads.acquire().await?;
        self.read_file_coming(url, limit, coming).await
    }

    /// Downloads a file as [`Self::download`] does, without waiting for a
    /// turn: one someone opened, such as the image the viewer shows, which
    /// shouldn't wait behind the previews and avatars a channel asks for.
    pub async fn download_now(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        allowed(url)?;
        self.read_file(url, limit).await
    }

    /// Downloads one of the files Discord's web client loads from
    /// `discord.com/assets/`, such as its sounds, by its name there (letters,
    /// digits and one dot), or from the test server's `/assets/`. Refuses a
    /// file over `limit` bytes.
    pub async fn client_asset(&self, name: &str, limit: usize) -> Result<Vec<u8>> {
        if name.is_empty()
            || name.matches('.').count() != 1
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        {
            bail!("not one of Discord's client files");
        }
        let base = client::test_server().unwrap_or("https://discord.com");
        self.read_file(&format!("{base}/assets/{name}"), limit)
            .await
    }

    /// Downloads a file without checking where it is from.
    /// A file over `limit` is refused as soon as its size is told, not once
    /// that much of it came.
    async fn read_file(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        self.read_file_coming(url, limit, &mut |_: &[u8], _: Option<u64>| {})
            .await
    }

    /// [`Self::read_file`], handing `coming` what came so far with each
    /// part, and the length told. A connection that breaks on the way goes on
    /// from where it was once: a preview has tries of its own after that.
    async fn read_file_coming(
        &self,
        url: &str,
        limit: usize,
        coming: &mut (dyn FnMut(&[u8], Option<u64>) + Send),
    ) -> Result<Vec<u8>> {
        let mut response = self.get_file(url).await?;
        let mut told = response.content_length();
        if told.is_some_and(|size| size > limit as u64) {
            return Err(TooLarge.into());
        }
        let version = version(response.headers());
        let mut breaks = 0;
        // The length told makes room only so far: it may be wrong.
        let room = told.map_or(0, |size| size.min(16 * MIB) as usize);
        let mut data = Vec::with_capacity(room);
        loop {
            let error = match self.next_chunk(&mut response).await {
                Ok(Some(chunk)) => {
                    data.extend_from_slice(&chunk);
                    if data.len() > limit {
                        return Err(TooLarge.into());
                    }
                    coming(&data, told);
                    continue;
                }
                Ok(None) => return Ok(data),
                Err(error) => error,
            };
            let size = data.len() as u64;
            let goes_on;
            (response, goes_on) = self
                .rest(url, version.as_ref(), size, &mut breaks, 1, error)
                .await?;
            if !goes_on {
                data.clear();
                told = response.content_length();
                if told.is_some_and(|size| size > limit as u64) {
                    return Err(TooLarge.into());
                }
            }
        }
    }

    /// Downloads a file from Discord's CDN or media proxy into `file` as it
    /// arrives, as [`Self::download`] does, returning its size. A connection
    /// that breaks on the way goes on from where it was ([`CONTINUES`]).
    pub async fn download_into(
        &self,
        url: &str,
        file: &mut std::fs::File,
        limit: u64,
    ) -> Result<u64> {
        allowed(url)?;
        self.fill(url, file, limit).await
    }

    async fn fill(&self, url: &str, file: &mut std::fs::File, limit: u64) -> Result<u64> {
        use std::io::{Seek, Write};
        let mut response = self.get_file(url).await?;
        if response.content_length().is_some_and(|size| size > limit) {
            return Err(TooLarge.into());
        }
        let mut version = version(response.headers());
        let mut size = 0u64;
        // The breaks since the file last got further by a good part, and how
        // far that was: one that starts over and breaks there again got no
        // further, or it would start over for good.
        let mut breaks = 0;
        let mut since = 0u64;
        loop {
            let error = match self.next_chunk(&mut response).await {
                Ok(Some(chunk)) => {
                    size += chunk.len() as u64;
                    if size > limit {
                        return Err(TooLarge.into());
                    }
                    file.write_all(&chunk).context("could not keep the file")?;
                    continue;
                }
                Ok(None) => break,
                Err(error) => error,
            };
            if size >= since + FURTHER {
                breaks = 0;
            }
            since = size.max(since);
            let goes_on;
            (response, goes_on) = self
                .rest(url, version.as_ref(), size, &mut breaks, CONTINUES, error)
                .await?;
            if !goes_on {
                file.set_len(0)
                    .and_then(|()| file.rewind())
                    .context("could not keep the file")?;
                size = 0;
                version = self::version(response.headers());
            }
        }
        file.flush().context("could not keep the file")?;
        Ok(size)
    }

    /// Asks for the rest of the file at `url`, of `version`, after it broke
    /// off with `error` past `size` bytes, while asking may still work: until
    /// it broke `most` times, which `breaks` counts. Whether the answer goes
    /// on from there; else it's the whole of it, as the file changed or no
    /// ranges are taken.
    async fn rest(
        &self,
        url: &str,
        version: Option<&header::HeaderValue>,
        size: u64,
        breaks: &mut u32,
        most: u32,
        mut error: anyhow::Error,
    ) -> Result<(Response, bool)> {
        let response = loop {
            let Some(version) = version.filter(|_| *breaks < most) else {
                return Err(error);
            };
            tokio::time::sleep(CONTINUE_WAIT * 2u32.pow(*breaks)).await;
            *breaks += 1;
            tracing::debug!(%error, size, "a download broke off, going on from there");
            let request = self
                .files(url)?
                .get(url)
                .header(header::RANGE, format!("bytes={size}-"))
                .header(header::IF_RANGE, version);
            match self.send_file(request).await {
                Ok(response) => break response,
                // Discord's own refusal, a 429 too, isn't asked again.
                Err(refused) if refused.is::<Refused>() => return Err(refused),
                Err(again) if may_work_later(&again) => error = again,
                Err(other) => return Err(other),
            }
        };
        if response.status() != StatusCode::PARTIAL_CONTENT {
            return Ok((response, false));
        }
        let start = response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|value| content_range(value.to_str().ok()?));
        if start.is_none_or(|(start, _)| start != size) {
            bail!("Discord sent another part of the file than the one asked for");
        }
        Ok((response, true))
    }

    /// Asks for an attachment's link signed anew, once its signature ran out.
    pub async fn renew_attachment(&self, url: &str) -> Result<String> {
        let renewed = self.renew_attachments(&[url.to_owned()]).await?;
        let (_, renewed) = renewed
            .into_iter()
            .next()
            .context("Discord gave no new link")?;
        Ok(renewed)
    }

    /// Asks for several attachments' links signed anew in one request, 50 at
    /// most: each with its new one, those Discord gives.
    pub async fn renew_attachments(&self, urls: &[String]) -> Result<Vec<(String, String)>> {
        let body = json!({ "attachment_urls": urls });
        let request = self.request(Method::POST, "/attachments/refresh-urls");
        let answer = self.json(with_json(request, &body)).await?;
        Ok(answer["refreshed_urls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|link| {
                let renewed = link["refreshed"].as_str()?;
                allowed(renewed).ok()?;
                Some((link["original"].as_str()?.to_owned(), renewed.to_owned()))
            })
            .collect())
    }

    /// Asks Discord's CDN or media proxy for a file's bytes from `from`, up
    /// to `to` when given, as a browser asks for the part of a video it
    /// plays: an HTTP Range request. A server that doesn't take ranges sends
    /// the whole file, which [`FilePart::start`] tells. Refuses a file over
    /// `limit` bytes.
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
        allowed(url)?;
        let range = match to {
            Some(to) => format!("bytes={from}-{}", to.saturating_sub(1)),
            None => format!("bytes={from}-"),
        };
        let response = self
            .send_file(self.files(url)?.get(url).header(header::RANGE, range))
            .await?;
        let (start, size) = if response.status() == StatusCode::PARTIAL_CONTENT {
            response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|value| content_range(value.to_str().ok()?))
                .context("Discord sent part of the file without saying which")?
        } else {
            (0, response.content_length())
        };
        if size.is_some_and(|size| size > limit) {
            return Err(TooLarge.into());
        }
        let stall = self.stall;
        let chunks =
            futures_util::stream::unfold(Some((response, start)), move |state| async move {
                let (mut response, at) = state?;
                match tokio::time::timeout(stall, response.chunk()).await {
                    Err(_) => Some((Err(Stalled.into()), None)),
                    Ok(Err(error)) => Some((
                        Err(anyhow::Error::new(error).context("the download stopped")),
                        None,
                    )),
                    Ok(Ok(None)) => None,
                    Ok(Ok(Some(chunk))) => {
                        crate::data_use::came(chunk.len() as u64);
                        let at = at + chunk.len() as u64;
                        if at > limit {
                            return Some((Err(TooLarge.into()), None));
                        }
                        Some((Ok(chunk), Some((response, at))))
                    }
                }
            });
        Ok(FilePart {
            start,
            size,
            chunks: Box::pin(chunks),
        })
    }

    /// Asks for a file, giving up if Discord doesn't answer within [`STALL`].
    async fn get_file(&self, url: &str) -> Result<Response> {
        self.send_file(self.files(url)?.get(url)).await
    }

    /// The client the file at `url` is asked for with.
    fn files(&self, url: &str) -> Result<Client> {
        if crate::message::unlocked_media(url) && !known(url) {
            outside(url).cloned()
        } else {
            Ok(self.http.now())
        }
    }

    /// Sends a request for a file as [`Self::get_file`] does.
    /// Files come as they are, never compressed on the way as the API's
    /// answers are: their size and byte ranges are the file's own, which
    /// limits and resumed downloads count on, and pictures and videos are
    /// compressed already.
    async fn send_file(&self, request: RequestBuilder) -> Result<Response> {
        let (client, request) = request
            .header(header::ACCEPT_ENCODING, "identity")
            .build_split();
        let request = request.context("could not build the request")?;
        if !crate::firewall::check(
            Some(request.method().as_str()),
            request.url(),
            "Discord files",
        ) {
            bail!(crate::firewall::BLOCKED);
        }
        let response = tokio::time::timeout(self.stall, client.execute(request))
            .await
            .map_err(|_| Stalled)?
            .context("could not reach Discord")?;
        if !response.status().is_success() {
            return Err(Refused(response.status()).into());
        }
        Ok(response)
    }
}

/// Refuses a file from anywhere but where [`known`] says, or a site Unlock
/// Embeds shows a picture or video of ([`outside`]).
fn allowed(url: &str) -> Result<()> {
    if !known(url) && !crate::message::unlocked_media(url) {
        bail!("not a Discord file");
    }
    Ok(())
}

/// Whether `url` is on Discord's CDN or media proxy, one of the GIF
/// providers' or games' pictures, or the test server's.
fn known(url: &str) -> bool {
    let test_file = client::test_server()
        .and_then(|server| url.strip_prefix(server))
        .is_some_and(|path| path.starts_with('/'));
    test_file
        || discord_file(url)
        || crate::gifs::provider_media(url)
        || crate::activity::outside_picture(url)
        || crate::people_plus::picture_allowed(url)
        || crate::larp::picture_allowed(url)
        || crate::emojiplus_hosts::picture_allowed(url)
}

/// The client for a site a message names, which Unlock Embeds shows a
/// picture or video of: without Discord's cookies, and only to the internet
/// (`safe_fetch.rs`), as anyone who can write here chooses the address.
fn outside(url: &str) -> Result<&'static Client> {
    static CLIENT: std::sync::OnceLock<Option<Client>> = std::sync::OnceLock::new();
    let parsed = reqwest::Url::parse(url).context("not a web address")?;
    if !crate::safe_fetch::public_url(&parsed) {
        bail!(crate::safe_fetch::LOCAL);
    }
    CLIENT
        .get_or_init(|| {
            crate::safe_fetch::builder(5)
                .user_agent(client::user_agent())
                .connect_timeout(std::time::Duration::from_secs(15))
                .https_only(true)
                .build()
                .ok()
        })
        .as_ref()
        .context("could not set up HTTPS")
}

/// Whether `url` is on Discord's CDN or its media proxy, which serves
/// embeds' pictures from `images-ext-1.discordapp.net` and the like.
fn discord_file(url: &str) -> bool {
    let Some(host) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .map(|(host, _)| host)
    else {
        return false;
    };
    let proxy = host
        .strip_prefix("images-ext-")
        .and_then(|host| host.strip_suffix(".discordapp.net"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
    proxy || host == "cdn.discordapp.com" || host == "media.discordapp.net"
}

#[cfg(test)]
mod tests {
    use crate::api::tests::breaks_off;

    /// A storage that failed for a moment had the message fail with its
    /// files; one that refused them still does.
    #[tokio::test]
    async fn files_the_storage_failed_to_take_go_again() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (answer, lost) in [
            ("503 Service Unavailable", Some(super::Lost::Upload)),
            ("403 Forbidden", None),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let storage = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                // The whole file: a socket closed on bytes unread takes its
                // answer with it.
                let mut request = Vec::new();
                while !request.ends_with(b"hello") {
                    let got = socket.read_buf(&mut request).await.unwrap();
                    assert!(got > 0, "the file was cut short");
                }
                let answer = format!("HTTP/1.1 {answer}\r\ncontent-length: 0\r\n\r\n");
                socket.write_all(answer.as_bytes()).await.unwrap();
                std::future::pending::<()>().await;
            });
            let target = format!(
                r#"{{"attachments":[{{"upload_url":"{storage}/up","upload_filename":"a/b"}}]}}"#
            );
            let target: &'static str = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{target}",
                target.len()
            )
            .leak();
            let mut api = super::Api::anonymous().unwrap();
            api.base = breaks_off(vec![target]).await.0;
            let error = api
                .upload("1", "a.txt", b"hello".to_vec(), None)
                .await
                .map(drop)
                .map_err(super::unposted)
                .unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("Discord's file storage answered {answer}.")
            );
            assert_eq!(super::lost(&error), lost);
            // Of the message itself, Discord may have taken it.
            let message = super::refusal(super::StatusCode::BAD_GATEWAY, &super::Value::Null);
            assert_eq!(super::lost(&message), None);
        }
    }

    /// What the storage below does with a file: how long it takes, and its
    /// answer, or none ever.
    type Takes = (u64, Option<&'static str>);

    /// A Discord and its storage on this computer, which takes each file as
    /// `takes` says for its name and how often it came before: an [`Api`]
    /// that asks it, and what went, as "PUT a.txt" and "DELETE a.txt".
    ///
    /// [`Api`]: super::Api
    async fn storage(
        takes: impl Fn(&str, usize) -> Takes + Send + Sync + 'static,
    ) -> (
        std::sync::Arc<super::Api>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mut api = super::Api::anonymous().unwrap();
        api.base = base.clone();
        let went = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let (heard, takes) = (went.clone(), std::sync::Arc::new(takes));
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let (heard, takes, base) = (heard.clone(), takes.clone(), base.clone());
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let (head, body) = loop {
                        // One given up on closes, or breaks off.
                        if socket.read_buf(&mut request).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let text = String::from_utf8_lossy(&request).into_owned();
                        let Some((head, body)) = text.split_once("\r\n\r\n") else {
                            continue;
                        };
                        let length = head
                            .to_lowercase()
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok())
                            .unwrap_or(0);
                        if body.len() >= length {
                            break (head.to_owned(), body.to_owned());
                        }
                    };
                    let asked = head.split_whitespace().take(2).collect::<Vec<_>>();
                    let name = asked[1].rsplit('/').next().unwrap().to_owned();
                    let (answer, body) = if asked[0] == "POST" {
                        let body: super::Value = serde_json::from_str(&body).unwrap();
                        let name = body["files"][0]["filename"].as_str().unwrap();
                        let target = super::json!({"attachments": [{
                            "upload_url": format!("{base}/up/{name}"),
                            "upload_filename": format!("up/{name}"),
                        }]});
                        ("200 OK", target.to_string())
                    } else {
                        let line = format!("{} {name}", asked[0]);
                        let before = {
                            let mut heard = heard.lock().unwrap();
                            let before = heard.iter().filter(|other| **other == line).count();
                            heard.push(line);
                            before
                        };
                        if asked[0] == "DELETE" {
                            ("204 No Content", String::new())
                        } else {
                            let (wait, answer) = takes(&name, before);
                            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                            match answer {
                                Some(answer) => (answer, String::new()),
                                None => return std::future::pending().await,
                            }
                        }
                    };
                    let answer = format!(
                        "HTTP/1.1 {answer}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    // Whoever asked may have gone.
                    drop(socket.write_all(answer.as_bytes()).await);
                    drop(socket.shutdown().await);
                });
            }
        });
        (std::sync::Arc::new(api), went)
    }

    fn three() -> Vec<(String, crate::upload_progress::Contents)> {
        ["a.txt", "b.txt", "c.txt"]
            .map(|name| (name.to_owned(), b"hello".to_vec().into()))
            .into()
    }

    /// What came to the storage that starts with `verb`, once `count` did.
    async fn came(went: &std::sync::Mutex<Vec<String>>, verb: &str, count: usize) -> Vec<String> {
        for _ in 0..500 {
            let mut came = went.lock().unwrap().clone();
            came.retain(|line| line.starts_with(verb));
            if came.len() >= count {
                came.sort();
                return came;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("fewer than {count} of {verb}: {:?}", went.lock().unwrap());
    }

    /// One file lost on its way had every other go again with it. Now it
    /// alone does, and all go with the message in their order.
    #[tokio::test]
    async fn only_the_file_that_was_lost_goes_again() {
        let (api, went) = storage(|name, before| match name {
            "b.txt" if before == 0 => (0, Some("503 Service Unavailable")),
            // It ends after the failure, and is kept all the same.
            "c.txt" => (200, Some("200 OK")),
            _ => (0, Some("200 OK")),
        })
        .await;
        let kept = super::Kept::new(api.clone());
        let progress = std::sync::Arc::new(crate::upload_progress::Progress::new(3));
        let (error, left) = api
            .upload_all("1", three(), kept.went(), true, Some(&progress))
            .await
            .map(drop)
            .unwrap_err();
        assert_eq!(
            super::lost(&super::unposted(error)),
            Some(super::Lost::Upload)
        );
        kept.keep(left);
        assert!(kept.any());
        let uploads = api
            .upload_all("1", three(), kept.went(), true, Some(&progress))
            .await
            .map_err(|(error, _)| error)
            .unwrap();
        let names: Vec<_> = uploads
            .iter()
            .map(|(upload, bytes)| (upload.uploaded_filename.as_str(), *bytes))
            .collect();
        assert_eq!(names, [("up/a.txt", 5), ("up/b.txt", 5), ("up/c.txt", 5)]);
        assert_eq!(
            progress.stage(),
            crate::upload_progress::Stage::Uploading { percent: 100 }
        );
        assert_eq!(
            came(&went, "PUT", 4).await,
            ["PUT a.txt", "PUT b.txt", "PUT b.txt", "PUT c.txt"]
        );
        // The message didn't take them in the end: they're deleted.
        kept.keep(uploads.into_iter().map(Some).collect());
        drop(kept);
        assert_eq!(
            came(&went, "DELETE", 3).await,
            ["DELETE a.txt", "DELETE b.txt", "DELETE c.txt"]
        );
    }

    /// A file refused for good fails the message at once: it waited for the
    /// others, however large.
    #[tokio::test]
    async fn a_file_refused_for_good_stops_the_others() {
        let (api, _) = storage(|name, _| match name {
            "a.txt" => (0, None),
            "b.txt" => (0, Some("403 Forbidden")),
            _ => (0, Some("200 OK")),
        })
        .await;
        for keeps in [true, false] {
            let uploading = api.upload_all("1", three(), Vec::new(), keeps, None);
            let (error, _) = tokio::time::timeout(std::time::Duration::from_secs(20), uploading)
                .await
                .expect("it waits for the file that never ends")
                .map(drop)
                .unwrap_err();
            assert_eq!(
                error.to_string(),
                "Discord's file storage answered 403 Forbidden."
            );
        }
    }

    /// A file changed since it went, or that a setting would send otherwise
    /// now, goes again; one its message took isn't deleted.
    #[tokio::test]
    async fn a_kept_file_counts_only_as_it_was() {
        let (api, went) = storage(|_, _| (0, Some("200 OK"))).await;
        let kept = super::Kept::new(api.clone());
        let upload = |name: &str| {
            let upload = super::Upload {
                filename: name.to_owned(),
                uploaded_filename: format!("up/{name}"),
                description: None,
                voice: None,
            };
            Some((upload, 5))
        };
        assert!(!kept.has(0, "as it is") && !kept.has(1, "as it is"));
        kept.keep(vec![upload("a.txt"), upload("b.txt")]);
        assert!(kept.has(0, "as it is"));
        assert!(!kept.has(1, "changed"));
        assert_eq!(came(&went, "DELETE", 1).await, ["DELETE b.txt"]);
        assert!(kept.any());
        kept.taken();
        assert!(!kept.any());
        drop(kept);
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(went.lock().unwrap().len(), 1);
    }

    /// Fresh uploads help only where the message was refused for those it
    /// named, not for what it says, nor where a file itself was refused.
    #[test]
    fn a_message_refused_for_its_uploads_is_told_apart() {
        let refused = |code: u64| {
            let body = super::json!({"code": code, "message": "no"});
            super::refusal(super::StatusCode::BAD_REQUEST, &body)
        };
        assert!(super::files_refused(&refused(50146)));
        assert!(super::files_refused(&refused(50035)));
        assert!(!super::files_refused(&refused(200_000)), "AutoMod");
        assert!(!super::files_refused(&super::unposted(refused(50035))));
        let failed = super::refusal(super::StatusCode::BAD_GATEWAY, &super::Value::Null);
        assert!(!super::files_refused(&failed));
    }

    #[test]
    fn upload_limits_follow_nitro_and_boosts() {
        use super::{MIB, upload_limit};
        assert_eq!(upload_limit(0, None), 20 * MIB, "without Nitro");
        assert_eq!(upload_limit(3, None), 50 * MIB, "Nitro Basic");
        assert_eq!(upload_limit(2, None), 500 * MIB, "Nitro");
        assert_eq!(upload_limit(0, Some(1)), 20 * MIB, "level 1 adds nothing");
        assert_eq!(upload_limit(0, Some(2)), 50 * MIB);
        assert_eq!(upload_limit(0, Some(3)), 100 * MIB);
        assert_eq!(upload_limit(2, Some(3)), 500 * MIB, "the larger wins");
    }

    #[tokio::test]
    async fn a_download_discord_stops_sending_gives_up() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        // The first answer stops partway through the file; the second never
        // comes. Both keep their connections open.
        tokio::spawn(async move {
            let mut held = vec![];
            for answer in [
                &b"HTTP/1.1 200 OK\r\ncontent-length: 8\r\n\r\nhalf"[..],
                b"",
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0; 1024]).await;
                socket.write_all(answer).await.unwrap();
                held.push(socket);
            }
            std::future::pending::<()>().await;
        });
        let mut api = super::Api::anonymous().unwrap();
        api.stall = std::time::Duration::from_millis(200);
        let url = format!("http://{address}/a.png");
        for _ in 0..2 {
            let error = api.read_file(&url, 1 << 10).await.unwrap_err();
            assert!(error.is::<super::Stalled>(), "{error:#}");
            assert!(super::may_work_later(&error));
        }
    }

    /// A saved file whose connection broke started over from nothing.
    #[tokio::test]
    async fn a_download_that_breaks_off_goes_on_from_there() {
        let whole = "HTTP/1.1 200 OK\r\netag: \"a\"\r\ncontent-length: 8\r\n\r\nhalf";
        let rest = "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 4-7/8\r\ncontent-length: 4\r\n\r\nmore";
        let changed = "HTTP/1.1 200 OK\r\netag: \"b\"\r\ncontent-length: 3\r\n\r\nnew";
        let api = super::Api::anonymous().unwrap();
        for (second, kept) in [(rest, "halfmore"), (changed, "new")] {
            let (base, asked) = breaks_off(vec![whole, second]).await;
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("file");
            let mut file = std::fs::File::create(&path).unwrap();
            let size = api
                .fill(&format!("{base}/a.zip"), &mut file, 1 << 10)
                .await
                .unwrap();
            assert_eq!(size, kept.len() as u64);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), kept);
            let asked = asked.await.unwrap();
            assert!(!asked[0].contains("\r\nrange:"), "{}", asked[0]);
            assert!(asked[1].contains("\r\nrange: bytes=4-\r\n"), "{}", asked[1]);
            assert!(asked[1].contains("\r\nif-range: \"a\"\r\n"), "{}", asked[1]);
        }

        // Nothing tells whether the rest would be the same file's: it fails.
        let unknown = "HTTP/1.1 200 OK\r\ncontent-length: 8\r\n\r\nhalf";
        let (base, _asked) = breaks_off(vec![unknown]).await;
        let mut file = tempfile::tempfile().unwrap();
        let url = format!("{base}/a.zip");
        assert!(api.fill(&url, &mut file, 1 << 10).await.is_err());
    }

    /// Where no ranges are taken each answer is the whole file, and one that
    /// broke past its first MiB each time was downloaded again for good.
    #[tokio::test]
    async fn a_download_that_only_starts_over_gives_up() {
        let part = "a".repeat(super::FURTHER as usize + 1);
        let whole: &'static str = format!(
            "HTTP/1.1 200 OK\r\netag: \"a\"\r\ncontent-length: {}\r\n\r\n{part}",
            super::FURTHER * 2
        )
        .leak();
        // One more than it may ask for.
        let answers = vec![whole; super::CONTINUES as usize + 2];
        let api = super::Api::anonymous().unwrap();
        let (base, asked) = breaks_off(answers).await;
        let mut file = tempfile::tempfile().unwrap();
        let url = format!("{base}/a.zip");
        let filled = api.fill(&url, &mut file, super::FURTHER * 4).await;
        assert!(filled.is_err());
        assert!(!asked.is_finished(), "it was asked for again and again");
        asked.abort();
    }

    /// A preview whose connection broke near its end was downloaded again
    /// from nothing.
    #[tokio::test]
    async fn a_preview_that_breaks_off_goes_on_from_there_once() {
        let whole = "HTTP/1.1 200 OK\r\netag: \"a\"\r\ncontent-length: 8\r\n\r\nhalf";
        let rest = "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 4-7/8\r\ncontent-length: 4\r\n\r\nmore";
        let changed = "HTTP/1.1 200 OK\r\netag: \"b\"\r\ncontent-length: 3\r\n\r\nnew";
        let api = super::Api::anonymous().unwrap();
        for (second, kept, told) in [(rest, "halfmore", 8), (changed, "new", 3)] {
            let (base, asked) = breaks_off(vec![whole, second]).await;
            let mut last = (vec![], None);
            let mut coming = |came: &[u8], told: Option<u64>| last = (came.to_vec(), told);
            let data = api
                .read_file_coming(&format!("{base}/a.png"), 1 << 10, &mut coming)
                .await
                .unwrap();
            assert_eq!(data, kept.as_bytes());
            assert_eq!(last, (data, Some(told)));
            let asked = asked.await.unwrap();
            assert!(asked[1].contains("\r\nrange: bytes=4-\r\n"), "{}", asked[1]);
        }
        let short = "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 4-7/8\r\ncontent-length: 4\r\n\r\nmo";
        let (base, _asked) = breaks_off(vec![whole, short]).await;
        let error = api.read_file(&format!("{base}/a.png"), 1 << 10).await;
        assert!(super::may_work_later(&error.unwrap_err()));
    }

    #[test]
    fn an_outside_picture_never_comes_from_this_network() {
        for home in [
            "https://127.0.0.1/a.png",
            "https://192.168.1.1/a.png",
            "https://localhost/a.png",
            "a.png",
        ] {
            assert!(super::outside(home).is_err(), "{home}");
        }
        assert!(super::outside("https://example.com/a.png").is_ok());
        assert!(super::known("https://cdn.discordapp.com/a/b.png"));
        assert!(!super::known("https://example.com/a.png"));
    }

    #[test]
    fn downloads_only_from_discord() {
        assert!(super::discord_file(
            "https://cdn.discordapp.com/attachments/1/2/a.png"
        ));
        assert!(super::discord_file(
            "https://images-ext-2.discordapp.net/external/x/https/example.com/a.png"
        ));
        assert!(!super::discord_file(
            "https://images-ext-.discordapp.net/a.png"
        ));
        assert!(!super::discord_file("https://example.com/a.png"));
        assert!(!super::discord_file(
            "https://cdn.discordapp.com.example.com/a.png"
        ));
    }
}
