//! What the GIF, sticker and emoji pickers show and keep.

use super::*;

impl Discord {
    /// The GIF picker's home: trending terms with a GIF each.
    pub async fn gifs_trending(&self) -> Result<crate::gifs::Trending> {
        Ok(crate::gifs::Trending::parse(
            &self.api.gifs_trending().await?,
        ))
    }

    /// The GIFs trending now.
    pub async fn gifs_trending_gifs(&self) -> Result<Vec<crate::gifs::Gif>> {
        Ok(crate::gifs::parse_list(
            &self.api.gifs_trending_gifs().await?,
        ))
    }

    /// GIFs for `query`.
    pub async fn gifs_search(&self, query: &str) -> Result<Vec<crate::gifs::Gif>> {
        Ok(crate::gifs::parse_list(&self.api.gifs_search(query).await?))
    }

    /// Up to `limit` terms to try instead of `query`.
    pub async fn gifs_suggest(&self, query: &str, limit: u32) -> Result<Vec<String>> {
        let terms = self.api.gifs_suggest(query, limit).await?;
        Ok(terms
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|term| term.as_str().map(str::to_owned))
            .collect())
    }

    /// Tells the provider a search for `query` led to the GIF `id`.
    pub async fn gif_select(&self, id: &str, query: &str) -> Result<()> {
        self.api.gif_select(id, query).await
    }

    /// Discord's default sticker packs as BACKCORD last saw them, to show
    /// until [`Self::sticker_packs`] answers.
    pub async fn kept_sticker_packs(&self) -> Option<cache::KeptStickerPacks> {
        tokio::task::spawn_blocking(cache::sticker_packs)
            .await
            .ok()
            .flatten()
    }

    /// Discord's default sticker packs, kept on disk too, for the picker's
    /// pictures to be fetched ahead of it opening.
    pub async fn sticker_packs(&self) -> Result<Vec<crate::stickers::Collection>> {
        let answer = self.api.sticker_packs().await?;
        let packs = crate::stickers::packs(&answer);
        let kept = packs.clone();
        let _ = tokio::task::spawn_blocking(move || cache::keep_sticker_packs(kept)).await;
        Ok(packs)
    }

    /// Posts sticker `id` in `channel`, as Discord's client does when one is
    /// clicked in the picker. The gateway shows the message.
    pub async fn send_sticker(&self, guild: &str, channel: &str, id: &str) -> Result<()> {
        let nonce = crate::message::nonce();
        let sent = self.api.send_sticker(channel, id, &nonce).await?;
        self.write_names().learn_message(server(guild), &sent);
        Ok(())
    }

    /// The account's favourite GIFs as BACKCORD last saw them, to show until
    /// [`Self::favorite_gifs`] answers.
    pub async fn kept_favorite_gifs(&self) -> Option<Vec<crate::gifs::Favorite>> {
        tokio::task::spawn_blocking(cache::favorite_gifs)
            .await
            .ok()
            .flatten()
    }

    /// The account's favourite GIFs, kept on disk too.
    pub async fn favorite_gifs(&self) -> Result<Vec<crate::gifs::Favorite>> {
        Ok(self.favorite_gifs_and_emojis().await?.0)
    }

    /// The account's favourite GIFs and its favourite and used emoji, which
    /// the same settings hold: one request for both, at a start.
    pub async fn favorite_gifs_and_emojis(
        &self,
    ) -> Result<(Vec<crate::gifs::Favorite>, crate::frecency::Emojis)> {
        let settings = self.used_settings().await?;
        let favorites = crate::gifs::read_favorites(&settings).unwrap_or_default();
        keep_favorite_gifs(favorites.clone()).await;
        Ok((
            favorites,
            crate::frecency::read_emojis(&settings).unwrap_or_default(),
        ))
    }

    /// The account's second settings, read whole, with the places and
    /// commands used kept for those who ask for them next.
    async fn used_settings(&self) -> Result<String> {
        let asked = self.used.asking();
        let settings = self.api.frecency_settings().await?;
        self.used.keep(&settings, &asked);
        Ok(settings)
    }

    /// The servers and channels this account used, by id, as Discord's
    /// clients counted them; see [`crate::frecency`].
    pub async fn places_used(&self) -> Result<Vec<(String, crate::frecency::Uses)>> {
        if let Some(kept) = self.used.take_places() {
            return Ok(kept);
        }
        let settings = self.used_settings().await?;
        self.used.take_places();
        Ok(crate::frecency::read_places(&settings).unwrap_or_default())
    }

    /// The app commands this account used, and when, as Discord's clients
    /// count them.
    pub async fn commands_used(&self) -> Result<Vec<(String, crate::frecency::Uses)>> {
        if let Some(kept) = self.used.take_commands() {
            return Ok(kept);
        }
        let settings = self.used_settings().await?;
        self.used.take_commands();
        Ok(crate::frecency::read_commands(&settings).unwrap_or_default())
    }

    /// Keeps `favorites` as the account's favourite GIFs, in place of the old.
    pub async fn set_favorite_gifs(&self, favorites: &[crate::gifs::Favorite]) -> Result<()> {
        self.api
            .set_frecency_settings(&crate::gifs::write_favorites(favorites))
            .await?;
        keep_favorite_gifs(favorites.to_vec()).await;
        Ok(())
    }

    /// Puts the account's favourite emoji in Discord's settings, as its
    /// client's star in the picker does: each a custom emoji's id or a
    /// Unicode emoji's Discord name, in the order they were starred.
    pub async fn set_favorite_emojis(&self, favorites: &[String]) -> Result<()> {
        self.api
            .set_frecency_settings(&crate::frecency::write_favorite_emojis(favorites))
            .await
    }
}

/// Keeps the favourite GIFs on disk, off the async threads.
pub async fn keep_favorite_gifs(favorites: Vec<crate::gifs::Favorite>) {
    let _ = tokio::task::spawn_blocking(move || cache::keep_favorite_gifs(&favorites)).await;
}
