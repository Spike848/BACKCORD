//! Pictures and files, from the cache or Discord.

use super::*;

impl Discord {
    /// Uploads the preview Discord shows of this account's live stream: a
    /// JPEG as a data URI.
    pub async fn stream_preview(&self, stream_key: &str, thumbnail: &str) -> Result<()> {
        self.api.stream_preview(stream_key, thumbnail).await
    }

    /// Tells this account's friends in the stream's server that it went
    /// live; see [`Api::notify_stream`].
    pub async fn notify_stream(&self, stream_key: &str) -> Result<()> {
        self.api.notify_stream(stream_key).await
    }

    /// The address of someone's live stream's preview; none before the first.
    pub async fn stream_preview_url(&self, stream_key: &str) -> Result<Option<String>> {
        self.api.stream_preview_url(stream_key).await
    }

    /// Downloads a file from Discord's CDN, or a picture kept on disk.
    pub async fn download(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        self.fetch(url, limit, true, None).await
    }

    /// Downloads a file as [`Self::download`] does, handing `coming` all
    /// that came of it so far as each part arrives, and the length told. One
    /// kept on disk comes whole, and `coming` hears nothing of it.
    pub async fn download_coming(
        &self,
        url: &str,
        limit: usize,
        coming: &mut (dyn FnMut(&[u8], Option<u64>) + Send),
    ) -> Result<Vec<u8>> {
        self.fetch(url, limit, true, Some(coming)).await
    }

    /// Downloads a file as [`Self::download`] does, without waiting behind
    /// the pictures downloading: one someone opened, saved or copied, or
    /// one whose caller keeps turns of its own, as avatars and icons do.
    pub async fn download_now(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        self.fetch(url, limit, false, None).await
    }

    /// The picture at `url` as it was kept on disk, if it was and it's
    /// within `limit`: what [`Self::download`] finds without downloading.
    pub async fn kept_picture(&self, url: &str, limit: usize) -> Option<Vec<u8>> {
        cache::picture(url).await.filter(|kept| kept.len() <= limit)
    }

    async fn fetch(
        &self,
        url: &str,
        limit: usize,
        queued: bool,
        coming: Option<&mut Coming<'_>>,
    ) -> Result<Vec<u8>> {
        // Local Edits: a server's icon or banner chosen from this PC;
        // LarpCord: a picture chosen from it for one's own profile.
        if url.starts_with(crate::localedit::FILE) {
            let path = crate::localedit::local_file(url)
                .or_else(|| crate::larp::local_file(url))
                .context("not a local picture")?;
            let bytes = tokio::fs::read(path).await?;
            anyhow::ensure!(bytes.len() <= limit, "the picture is too large");
            return Ok(bytes);
        }
        // An activity names a game's icon by the game until Discord says
        // which picture it is.
        let icon;
        let url = match activity::icon_application(url) {
            Some(application) => {
                icon = self
                    .application_icon(application)
                    .await?
                    .context("the application has no icon")?;
                icon.as_str()
            }
            None => url,
        };
        if let Some(kept) = cache::picture(url).await.filter(|kept| kept.len() <= limit) {
            tracing::trace!(url = %crate::safe_fetch::logged(url), bytes = kept.len(), "read a Discord picture from cache");
            return Ok(kept);
        }
        tracing::trace!(url = %crate::safe_fetch::logged(url), queued, "fetching a Discord picture from network");
        let data = match (queued, coming) {
            (true, Some(coming)) => self.api.download_coming(url, limit, coming).await?,
            (true, None) => self.api.download(url, limit).await?,
            (false, _) => self.api.download_now(url, limit).await?,
        };
        cache::keep_picture(url, data)
            .await
            .context("the picture was lost while it was kept")
    }

    /// The address of an application's icon, asked of Discord once.
    async fn application_icon(&self, application: &str) -> Result<Option<String>> {
        self.application_icons
            .find(application, |ids| async move {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                self.api.public_applications(&ids).await
            })
            .await
    }

    /// Downloads a file from Discord's CDN into `file` as it arrives,
    /// returning its size, as a GIF favourite's is kept.
    pub async fn download_into(
        &self,
        url: &str,
        file: &mut std::fs::File,
        limit: u64,
    ) -> Result<u64> {
        self.api.download_into(url, file, limit).await
    }

    /// An attachment's link signed anew, as [`Api::renew_attachment`] has it.
    pub async fn renew_attachment(&self, url: &str) -> Result<String> {
        self.api.renew_attachment(url).await
    }

    /// Several links signed anew at once, as [`Api::renew_attachments`] has it.
    pub async fn renew_attachments(&self, urls: &[String]) -> Result<Vec<(String, String)>> {
        self.api.renew_attachments(urls).await
    }

    /// Asks Discord's CDN for a file's bytes from `from`, up to `to`, as
    /// [`Api::download_part`] does; a video plays while it downloads.
    pub async fn download_part(
        &self,
        url: &str,
        from: u64,
        to: Option<u64>,
        limit: u64,
    ) -> Result<
        api::FilePart<
            impl futures_util::Stream<Item = Result<impl std::ops::Deref<Target = [u8]> + Send + use<>>>
            + Send
            + Unpin
            + use<>,
        >,
    > {
        self.api.download_part(url, from, to, limit).await
    }
}

/// Discord takes sounds up to 512 KiB.
pub(super) const SOUND_FILE_LIMIT: usize = 1 << 20;
