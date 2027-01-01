//! The GIF picker, as Discord's client has it beside the emoji: a home of
//! trending terms, a search, the trending GIFs and the account's favourites.
//! A click sends a GIF's page as a message; Shift puts it in the composer.
//! The picker keeps pictures only for the GIFs on screen, or about to be,
//! and none once it closes. A picture whose tile grows, as the picker widens,
//! is fetched again larger, the smaller one showing until it comes.

use super::*;
use crate::chat::{FavoriteGif, Gif, GifCategory};
use crate::image_extras::GifProvider;

/// `url` without the signature Discord gives an attached file's address for a
/// while: what tells one GIF from another.
pub fn gif_key(url: &str) -> String {
    #[cfg(feature = "discord")]
    let key = crate::discord_text::favorite_key(url);
    #[cfg(not(feature = "discord"))]
    let key = url.to_owned();
    key
}

/// Whether `url` is the GIF with this [`gif_key`]. Asked of every favourite
/// for each star drawn, so an address is only taken apart when it's as long.
fn is_gif(url: &str, key: &str) -> bool {
    let page = key.split('?').next().unwrap_or(key);
    url == key || url.starts_with(page) && url.contains('?') && gif_key(url) == key
}

/// GIF Transfer's file of the favourite GIFs: a JSON list of each one's
/// page, picture and size, which [`read_favorite_gifs_file`] reads back,
/// in this account or another.
pub fn favorite_gifs_file(favorites: &[FavoriteGif]) -> String {
    let mut ordered: Vec<&FavoriteGif> = favorites.iter().collect();
    ordered.sort_by_key(|favorite| favorite.order);
    let list: Vec<serde_json::Value> = ordered
        .iter()
        .map(|favorite| {
            serde_json::json!({
                "url": favorite.url,
                "src": favorite.src,
                "width": favorite.width,
                "height": favorite.height,
            })
        })
        .collect();
    serde_json::to_string_pretty(&list).unwrap_or_default()
}

/// The GIFs in a file [`favorite_gifs_file`] wrote, or in a list of links,
/// one a line (each its own page and picture); web links only.
pub fn read_favorite_gifs_file(text: &str) -> Vec<Gif> {
    let web = |link: &str| link.starts_with("https://") || link.starts_with("http://");
    if let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(text.trim()) {
        return list
            .iter()
            .filter_map(|item| {
                let field = |name: &str| item.get(name).and_then(|value| value.as_str());
                let url = field("url")?;
                let src = field("src").unwrap_or(url);
                let size = |name: &str| {
                    item.get(name)
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|side| u32::try_from(side).ok())
                        .unwrap_or(0)
                };
                (web(url) && web(src)).then(|| Gif {
                    url: url.to_owned(),
                    src: src.to_owned(),
                    gif_src: src.to_owned(),
                    width: size("width"),
                    height: size("height"),
                    ..Gif::default()
                })
            })
            .collect();
    }
    text.lines()
        .map(str::trim)
        .filter(|line| web(line) && !line.contains(char::is_whitespace))
        .map(|line| Gif {
            url: line.to_owned(),
            src: line.to_owned(),
            gif_src: line.to_owned(),
            ..Gif::default()
        })
        .collect()
}

/// What the picker shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GifView {
    /// The Favorites tile, "Trending GIFs" and the trending terms.
    #[default]
    Home,
    Trending,
    Favorites,
    /// What the search field finds.
    Search,
}

/// A picture the picker shows, by its address.
#[derive(Clone, Debug)]
pub enum GifPicture {
    Loading,
    Shown(Arc<Picture>),
    Failed,
}

/// A picture the picker shows, and the size it was last asked for at.
#[derive(Clone, Debug)]
pub struct AskedPicture {
    pub picture: GifPicture,
    size: (u32, u32),
}

impl AskedPicture {
    /// Its tile has grown past a tenth over the size it was asked for at, and
    /// the picture filled that: a larger one would be sharper. A picture
    /// smaller than its tile keeps its own size, larger or not.
    fn outgrown(&self, width: u32, height: u32) -> bool {
        let GifPicture::Shown(picture) = &self.picture else {
            return false;
        };
        let (asked_width, asked_height) = self.size;
        let filled = picture.width + 1 >= asked_width || picture.height + 1 >= asked_height;
        filled
            && u64::from(width) * 10 > u64::from(asked_width) * 11
            && u64::from(height) * 10 > u64::from(asked_height) * 11
    }
}

#[derive(Clone, Debug, Default)]
pub struct GifPicker {
    pub open: bool,
    pub view: GifView,
    /// The search field: a search, or in Favorites a filter. It stays as it
    /// was when the picker opens again, as Discord's does.
    pub query: String,
    /// The home's trending terms, kept once they came, and a GIF for its
    /// "Trending GIFs" tile.
    pub categories: Vec<GifCategory>,
    pub trending_preview: Option<Gif>,
    pub home_loading: bool,
    pub home_error: Option<String>,
    /// GIF Provider's choice that the home and the results came from.
    provider: Option<GifProvider>,
    /// The GIFs found: a search's, or those trending.
    pub results: Vec<Gif>,
    /// What they're for: a search, or `None` for those trending; `None`
    /// outside while nothing was asked.
    results_for: Option<Option<String>>,
    pub loading: bool,
    pub error: Option<String>,
    /// Terms to try instead, for the search shown.
    pub suggestions: Vec<String>,
    suggested: Option<String>,
    pub pictures: HashMap<String, AskedPicture>,
    /// The favourites were asked for, and those shown are Discord's rather
    /// than those kept on disk.
    favorites_asked: bool,
    favorites_fresh: bool,
    /// This start asked for what the picker fetches ahead.
    #[cfg(feature = "discord")]
    prefetched: bool,
    /// Stars used before Discord's favourites came, each adding a GIF or
    /// taking one out: they show at once and reach Discord's once they come,
    /// so a change made elsewhere meanwhile stays.
    starred: Vec<(Gif, bool)>,
}

impl GifPicker {
    /// The search the results are for, once they're a search's.
    fn searched(&self) -> Option<&str> {
        self.results_for.as_ref()?.as_deref()
    }

    /// No answer can come any more: what was asked for may be asked again,
    /// as the picker opens or its tiles show.
    pub(super) fn stopped(&mut self) {
        self.home_loading = false;
        self.favorites_asked = false;
        if self.loading {
            self.loading = false;
            self.error = Some(STOPPED.into());
        }
        self.pictures
            .retain(|_, asked| !matches!(asked.picture, GifPicture::Loading));
    }
}

impl AppState {
    /// The favourites the picker lists: the newest first, those whose page
    /// has the filter's letters when there is one, as Discord's client
    /// filters them.
    pub fn shown_favorite_gifs(&self) -> Vec<&FavoriteGif> {
        self.tagged_favorite_gifs(&[])
    }

    /// The same, and those with one of the `tags` (GIF Collections': each a
    /// name and its GIFs' addresses) whose name has the filter's letters.
    pub fn tagged_favorite_gifs(&self, tags: &[(String, Vec<String>)]) -> Vec<&FavoriteGif> {
        let squash = |text: &str| -> String {
            text.chars()
                .filter(|c| !matches!(c, '-' | '_' | ' '))
                .flat_map(char::to_lowercase)
                .collect()
        };
        let filter = squash(&self.gifs.query);
        let named: std::collections::HashSet<String> = tags
            .iter()
            .filter(|(name, _)| !filter.is_empty() && squash(name).contains(&filter))
            .flat_map(|(_, urls)| urls.iter().map(|url| gif_key(url)))
            .collect();
        let mut favorites: Vec<&FavoriteGif> = self
            .favorite_gifs
            .iter()
            .flatten()
            .filter(|favorite| {
                filter.is_empty()
                    || squash(&favorite.url).contains(&filter)
                    || !named.is_empty() && named.contains(&gif_key(&favorite.url))
            })
            .collect();
        favorites.sort_by_key(|favorite| std::cmp::Reverse(favorite.order));
        favorites
    }

    /// Whether the GIF at `url` is a favourite, its address signed again or
    /// not.
    pub fn is_favorite_gif(&self, url: &str) -> bool {
        let key = gif_key(url);
        self.favorite_gifs
            .iter()
            .flatten()
            .any(|favorite| is_gif(&favorite.url, &key))
    }

    /// The GIF picker is offered: in a Discord room this account can write in.
    pub fn can_pick_gifs(&self) -> bool {
        !self.preview
            && self.selected.as_deref().is_some_and(|room| {
                Network::of(room) == Network::Discord && self.can_write_in(room)
            })
    }
}

impl Application {
    /// Lets go of what another provider answered, once GIF Provider's choice
    /// changed.
    fn gif_provider_changed(&mut self) {
        let provider = crate::image_extras::gif_provider().map(|(provider, _)| provider);
        let picker = &mut self.state.gifs;
        if picker.provider == provider {
            return;
        }
        picker.provider = provider;
        picker.categories.clear();
        picker.trending_preview = None;
        picker.home_loading = false;
        picker.home_error = None;
        picker.results.clear();
        picker.results_for = None;
        picker.loading = false;
        picker.error = None;
    }

    pub(super) fn open_gifs(&mut self) -> Vec<Effect> {
        if !self.state.can_pick_gifs() {
            return vec![];
        }
        self.gif_provider_changed();
        let picker = &mut self.state.gifs;
        picker.open = true;
        // Better GIF Picker, in Plugins: it opens on the favourites.
        if crate::compose_plus::with(|config| config.gif_favorites) {
            // What was searched for before isn't a filter of theirs.
            if picker.view != GifView::Favorites {
                picker.query.clear();
            }
            picker.view = GifView::Favorites;
        }
        let mut effects = vec![];
        if picker.categories.is_empty() && !picker.home_loading {
            picker.home_loading = true;
            picker.home_error = None;
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::GifCategories,
            )));
        }
        // A search that failed tries again, and one whose answer was let go of
        // with its provider asks the new one.
        let again = match (&picker.results_for, picker.view) {
            (Some(asked), _) if picker.error.is_some() => Some(asked.clone()),
            (None, GifView::Trending) => Some(None),
            (None, GifView::Search) if !picker.query.trim().is_empty() => {
                Some(Some(picker.query.trim().to_owned()))
            }
            _ => None,
        };
        if let Some(asked) = again {
            effects.extend(self.ask_gifs(asked));
        }
        effects.extend(self.load_favorite_gifs());
        effects
    }

    /// Asks for the favourite GIFs and the picker's home once, at a start, so
    /// their pictures are fetched ahead before the picker is ever opened.
    /// Opening the picker finds both answered, or tries again if one failed.
    #[cfg(feature = "discord")]
    pub(super) fn prefetch_gifs(&mut self) -> Vec<Effect> {
        if self.state.preview || std::mem::replace(&mut self.state.gifs.prefetched, true) {
            return vec![];
        }
        self.gif_provider_changed();
        // The home's answer first: it is one small request, and its terms' pictures
        // are what the home draws. The favourites' list is the larger call, and
        // the GIFs it leads to take the longest to fetch, so it follows. A chat
        // window's picker, seldom opened, asks as it opens instead: the home the
        // main window kept on disk shows at once, but for a provider's, which
        // isn't kept.
        let kept = scheduled::chat_window() && crate::image_extras::gif_provider().is_none();
        let mut effects = vec![];
        if !kept && self.state.gifs.categories.is_empty() && !self.state.gifs.home_loading {
            self.state.gifs.home_loading = true;
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::GifCategories,
            )));
        }
        effects.extend(self.load_favorite_gifs());
        effects
    }

    /// Asks for the favourites once, as opening the picker or pointing at a
    /// GIF's star does first.
    pub(super) fn load_favorite_gifs(&mut self) -> Vec<Effect> {
        if self.state.gifs.favorites_fresh || self.state.gifs.favorites_asked || self.state.preview
        {
            return vec![];
        }
        self.state.gifs.favorites_asked = true;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::FavoriteGifs,
        ))]
    }

    /// Asks for the favourite emoji again, which come with the favourite GIFs,
    /// even when the GIFs came by themselves in an update.
    #[cfg(feature = "discord")]
    pub(super) fn load_favorite_emojis(&mut self) -> Vec<Effect> {
        if self.state.preview || std::mem::replace(&mut self.state.gifs.favorites_asked, true) {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::FavoriteGifs,
        ))]
    }

    /// Closes the picker, letting go of its pictures.
    pub(super) fn close_gifs(&mut self) -> Vec<Effect> {
        self.state.gifs.open = false;
        self.state.gifs.pictures = HashMap::new();
        vec![]
    }

    /// The search field changed, after a pause in typing: search for it,
    /// or in Favorites filter them.
    pub(super) fn search_gifs(&mut self, query: String) -> Vec<Effect> {
        self.gif_provider_changed();
        let picker = &mut self.state.gifs;
        picker.query.clone_from(&query);
        if picker.view == GifView::Favorites {
            return vec![];
        }
        let query = query.trim().to_owned();
        if query.is_empty() {
            picker.view = GifView::Home;
            return vec![];
        }
        picker.view = GifView::Search;
        if picker.searched() == Some(query.as_str()) && picker.error.is_none() {
            return vec![];
        }
        self.ask_gifs(Some(query))
    }

    /// Shows one of the picker's views; the home empties the search.
    pub(super) fn show_gifs(&mut self, view: GifView) -> Vec<Effect> {
        self.gif_provider_changed();
        let picker = &mut self.state.gifs;
        picker.view = view;
        match view {
            // Another provider's home was let go of.
            GifView::Home
                if picker.open
                    && picker.categories.is_empty()
                    && !picker.home_loading
                    && picker.home_error.is_none() =>
            {
                picker.query.clear();
                picker.home_loading = true;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::GifCategories,
                ))]
            }
            GifView::Home | GifView::Favorites => {
                picker.query.clear();
                vec![]
            }
            GifView::Trending => {
                picker.query.clear();
                if picker.results_for == Some(None) && picker.error.is_none() {
                    vec![]
                } else {
                    self.ask_gifs(None)
                }
            }
            GifView::Search => vec![],
        }
    }

    /// A trending term's tile: search for it at once.
    pub(super) fn search_gif_category(&mut self, name: String) -> Vec<Effect> {
        self.gif_provider_changed();
        let picker = &mut self.state.gifs;
        picker.view = GifView::Search;
        picker.query.clone_from(&name);
        if picker.searched() == Some(name.as_str()) && picker.error.is_none() {
            return vec![];
        }
        self.ask_gifs(Some(name))
    }

    fn ask_gifs(&mut self, query: Option<String>) -> Vec<Effect> {
        let picker = &mut self.state.gifs;
        picker.results.clear();
        picker.results_for = Some(query.clone());
        picker.loading = true;
        picker.error = None;
        picker.suggestions.clear();
        picker.suggested = None;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Gifs(
            query,
        )))]
    }

    /// The pictures of the GIFs on screen, then of those about to be, each
    /// with the size to decode it at; the rest are let go. `near_end` says the list is
    /// scrolled near its end, where a search suggests other terms.
    pub(super) fn gifs_shown(
        &mut self,
        shown: Vec<(String, u32, u32)>,
        near_end: bool,
    ) -> Vec<Effect> {
        let picker = &mut self.state.gifs;
        if !picker.open {
            return vec![];
        }
        picker
            .pictures
            .retain(|url, _| shown.iter().any(|(shown, _, _)| shown == url));
        // The worker takes what was asked last first: with some asked for now,
        // those still coming are asked for again, which only moves them up
        // beside these, or a scroll's next tiles would go before those in sight.
        let more = shown
            .iter()
            .any(|(url, _, _)| !url.is_empty() && !picker.pictures.contains_key(url));
        let mut effects = vec![];
        for (url, mut width, mut height) in shown {
            if url.is_empty() {
                continue;
            }
            match picker.pictures.get_mut(&url) {
                Some(asked) if asked.outgrown(width, height) => asked.size = (width, height),
                Some(asked) if more && matches!(asked.picture, GifPicture::Loading) => {
                    (width, height) = asked.size;
                }
                Some(_) => continue,
                None => {
                    let asked = AskedPicture {
                        picture: GifPicture::Loading,
                        size: (width, height),
                    };
                    picker.pictures.insert(url.clone(), asked);
                }
            }
            let favorite = self
                .state
                .favorite_gifs
                .iter()
                .flatten()
                .any(|favorite| favorite.src == url);
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::GifPicture {
                    url,
                    width,
                    height,
                    favorite,
                },
            )));
        }
        if near_end
            && picker.view == GifView::Search
            && !picker.loading
            && let Some(query) = picker.searched().map(str::to_owned)
            && picker.suggested.as_deref() != Some(query.as_str())
        {
            picker.suggested = Some(query.clone());
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::GifSuggestions(query),
            )));
        }
        effects
    }

    /// A GIF clicked, by its page: sends it as a message on its own, which
    /// takes the composer's reply with it, or with `insert` puts it in the composer. The picker closes.
    pub(super) fn pick_gif(&mut self, url: String, insert: bool) -> Vec<Effect> {
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        if !self.state.can_pick_gifs() {
            return vec![];
        }
        let picked = self
            .state
            .gifs
            .results
            .iter()
            .find(|gif| gif.url == url)
            .and_then(|gif| gif.id.clone());
        let query = (self.state.gifs.view == GifView::Search)
            .then(|| self.state.gifs.searched().map(str::to_owned))
            .flatten();
        let mut effects = self.close_gifs();
        if insert {
            let draft = self.state.draft();
            let space = if draft.is_empty() || draft.ends_with(' ') {
                ""
            } else {
                " "
            };
            let body = format!("{draft}{space}{url}");
            effects.extend(self.set_draft(body));
            return effects;
        }
        let replied = self.state.compose.remove(&room);
        let (reply, quiet_reply) = match &replied {
            Some(Compose::Reply { item, ping, .. }) => (Some(item.clone()), !ping),
            _ => (None, false),
        };
        // It comes back should the GIF not go.
        self.sent_reply = replied.map(|compose| (room.clone(), compose));
        let options = chat::SendOptions {
            quiet_reply,
            gif: true,
            ..Default::default()
        };
        effects.extend(self.jump_to_present());
        effects.push(Effect::Backend(Command::Send {
            room,
            body: url,
            reply,
            options,
            files: vec![],
        }));
        if let (Some(id), Some(query)) = (picked, query) {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::GifPicked { id, query },
            )));
        }
        effects
    }

    /// Adds a GIF in the picker to the favourites, by its page, or takes
    /// it out.
    pub(super) fn favorite_gif(&mut self, url: String) -> Vec<Effect> {
        let gif = self
            .state
            .gifs
            .results
            .iter()
            .find(|gif| gif.url == url)
            .cloned()
            .unwrap_or(Gif {
                url,
                ..Default::default()
            });
        self.star_gif(gif)
    }

    /// Adds `gif` to the favourites, unless it's one.
    pub(super) fn keep_favorite_gif(&mut self, gif: Gif) -> Vec<Effect> {
        if self.state.is_favorite_gif(&gif.url) {
            return vec![];
        }
        self.star_gif(gif)
    }

    /// Adds a message's GIF, by item and attachment, or takes it out.
    pub(super) fn favorite_message_gif(&mut self, item: String, index: usize) -> Vec<Effect> {
        let Some(gif) = self
            .state
            .message(&item)
            .and_then(|message| message.attachments.get(index))
            .and_then(|attachment| {
                if crate::extras::favorite_media() {
                    attachment.as_gif()
                } else {
                    attachment.gif.clone()
                }
            })
        else {
            return vec![];
        };
        self.star_gif(gif)
    }

    /// GIF Transfer: adds the GIFs not among the favourites yet, keeping
    /// them all on Discord in one change; before Discord's have come, once
    /// they do.
    pub(super) fn import_favorite_gifs(&mut self, gifs: Vec<Gif>) -> Vec<Effect> {
        let gifs: Vec<Gif> = gifs
            .into_iter()
            .filter(|gif| !gif.url.is_empty() && !gif.src.is_empty())
            .collect();
        if gifs.is_empty() {
            return vec![];
        }
        let mut changed = false;
        if let Some(favorites) = &mut self.state.favorite_gifs {
            for gif in &gifs {
                changed |= star(favorites, gif, true);
            }
        }
        if changed {
            self.state.favorite_gifs_changed += 1;
        }
        if !self.state.gifs.favorites_fresh {
            self.state
                .gifs
                .starred
                .extend(gifs.into_iter().map(|gif| (gif, true)));
            return self.load_favorite_gifs();
        }
        if !changed {
            return vec![];
        }
        let favorites = self.state.favorite_gifs.clone().unwrap_or_default();
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SetFavoriteGifs(favorites),
        ))]
    }

    /// Adds a GIF to the favourites or takes it out, keeping them all on
    /// Discord; before Discord's have come, once they do.
    fn star_gif(&mut self, gif: Gif) -> Vec<Effect> {
        let add = !self.state.is_favorite_gif(&gif.url);
        if add && gif.src.is_empty() {
            return vec![];
        }
        if let Some(favorites) = &mut self.state.favorite_gifs
            && star(favorites, &gif, add)
        {
            self.state.favorite_gifs_changed += 1;
        }
        if !self.state.gifs.favorites_fresh {
            self.state.gifs.starred.push((gif, add));
            return self.load_favorite_gifs();
        }
        let favorites = self.state.favorite_gifs.clone().unwrap_or_default();
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SetFavoriteGifs(favorites),
        ))]
    }

    pub(super) fn gif_categories_came(
        &mut self,
        provider: Option<GifProvider>,
        result: Result<(Vec<GifCategory>, Option<Gif>), String>,
    ) {
        let picker = &mut self.state.gifs;
        // Asked before GIF Provider's choice changed: the new one was asked
        // since, or is as the picker opens.
        if picker.provider != provider {
            return;
        }
        picker.home_loading = false;
        match result {
            Ok((categories, preview)) => {
                picker.categories = categories;
                picker.trending_preview = preview;
            }
            Err(error) => picker.home_error = Some(error),
        }
    }

    pub(super) fn gifs_came(
        &mut self,
        provider: Option<GifProvider>,
        query: Option<String>,
        result: Result<Vec<Gif>, String>,
    ) {
        let picker = &mut self.state.gifs;
        if picker.provider != provider || picker.results_for.as_ref() != Some(&query) {
            return;
        }
        picker.loading = false;
        match result {
            Ok(gifs) => picker.results = gifs,
            Err(error) => picker.error = Some(error),
        }
    }

    pub(super) fn gif_suggestions_came(
        &mut self,
        provider: Option<GifProvider>,
        query: String,
        terms: Vec<String>,
    ) {
        let picker = &mut self.state.gifs;
        if picker.provider == provider && picker.searched() == Some(query.as_str()) {
            picker.suggestions = terms;
        }
    }

    pub(super) fn favorite_gifs_came(
        &mut self,
        result: Result<Vec<FavoriteGif>, String>,
    ) -> Vec<Effect> {
        self.state.gifs.favorites_asked = false;
        match result {
            Ok(mut favorites) => {
                let picker = &mut self.state.gifs;
                picker.favorites_fresh = true;
                let mut starred = false;
                for (gif, add) in std::mem::take(&mut picker.starred) {
                    starred |= star(&mut favorites, &gif, add);
                }
                self.state.favorite_gifs = Some(favorites);
                self.state.favorite_gifs_changed += 1;
                let mut effects: Vec<Effect> = self.prefetch_favorites().into_iter().collect();
                if starred {
                    let favorites = self.state.favorite_gifs.clone().unwrap_or_default();
                    effects.push(Effect::Backend(Command::Discord(
                        DiscordCommand::SetFavoriteGifs(favorites),
                    )));
                }
                effects
            }
            // The stars used meanwhile wait for the next try.
            Err(error) => {
                tracing::warn!(%error, "could not load the favourite GIFs");
                vec![]
            }
        }
    }

    /// Shows the favourites kept on disk, with the stars used since, until
    /// Discord's come.
    pub(super) fn kept_favorite_gifs_came(&mut self, mut favorites: Vec<FavoriteGif>) {
        let picker = &self.state.gifs;
        if picker.favorites_fresh {
            return;
        }
        for (gif, add) in &picker.starred {
            star(&mut favorites, gif, *add);
        }
        self.state.favorite_gifs = Some(favorites);
        self.state.favorite_gifs_changed += 1;
    }

    /// Fetches ahead what's cheap to keep of Discord's list of favourite GIFs,
    /// on Discord's worker, keeping the cache to the list as it does. Nothing
    /// is held: the files go to the disk, and a tile decodes one when it shows
    /// it. The list kept on disk may be out of date, so it doesn't ask.
    fn prefetch_favorites(&self) -> Option<Effect> {
        let mut seen = HashSet::new();
        let urls = self
            .state
            .favorite_gifs
            .as_ref()?
            .iter()
            .filter(|favorite| !favorite.src.is_empty() && seen.insert(favorite.src.as_str()))
            .map(|favorite| favorite.src.clone())
            .collect();
        Some(Effect::Backend(Command::Discord(
            DiscordCommand::PrefetchFavorites(urls),
        )))
    }

    pub(super) fn gif_picture_came(&mut self, url: String, picture: Option<Arc<Picture>>) {
        let Some(asked) = self.state.gifs.pictures.get_mut(&url) else {
            return;
        };
        match (picture, &asked.picture) {
            // A larger picture that didn't come, or one no larger than that
            // shown, as an earlier ask's coming late, leaves it.
            (None, GifPicture::Shown(_)) => {}
            (Some(picture), GifPicture::Shown(shown)) if picture.width <= shown.width => {}
            (picture, _) => {
                asked.picture = picture.map_or(GifPicture::Failed, GifPicture::Shown);
            }
        }
    }
}

/// Adds `gif` to `favorites`, or takes it out; whether that changed them.
fn star(favorites: &mut Vec<FavoriteGif>, gif: &Gif, add: bool) -> bool {
    let key = gif_key(&gif.url);
    let before = favorites.len();
    if !add {
        // Kept twice, under two signatures, both go.
        favorites.retain(|favorite| !is_gif(&favorite.url, &key));
    } else if !favorites.iter().any(|kept| is_gif(&kept.url, &key)) {
        let added = FavoriteGif::of(gif, favorites);
        favorites.push(added);
    }
    favorites.len() != before
}

#[cfg(test)]
mod transfer_tests {
    use super::*;

    #[test]
    #[cfg(feature = "discord")]
    fn a_file_signed_again_is_the_same_favourite() {
        let signed = |signature: &str| Gif {
            url: format!("https://cdn.discordapp.com/attachments/1/2/a.gif{signature}"),
            src: "https://media.discordapp.net/a.gif".into(),
            ..Gif::default()
        };
        let mut favorites = Vec::new();
        assert!(star(&mut favorites, &signed("?ex=1&is=2&hm=3"), true));
        assert!(!star(&mut favorites, &signed("?ex=7&is=8&hm=9"), true));
        assert!(!star(&mut favorites, &signed(""), true));
        assert!(
            !star(&mut favorites, &signed("?width=40"), false),
            "another"
        );
        // Kept twice before, both go with one star.
        let twice = FavoriteGif::of(&signed("?ex=4&is=5&hm=6"), &favorites);
        favorites.push(twice);
        assert!(star(&mut favorites, &signed("?ex=7&is=8&hm=9"), false));
        assert!(favorites.is_empty());
    }

    #[test]
    fn gif_transfer_writes_the_favourites_and_reads_them_back() {
        let favorites = vec![
            FavoriteGif {
                url: "https://tenor.com/b".into(),
                src: "https://media.tenor.com/b.gif".into(),
                video: false,
                width: 10,
                height: 20,
                order: 2,
            },
            FavoriteGif {
                url: "https://tenor.com/a".into(),
                src: "https://media.tenor.com/a.gif".into(),
                video: false,
                width: 1,
                height: 2,
                order: 1,
            },
        ];
        let read = read_favorite_gifs_file(&favorite_gifs_file(&favorites));
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].url, "https://tenor.com/a");
        assert_eq!(read[1].src, "https://media.tenor.com/b.gif");
        assert_eq!((read[1].width, read[1].height), (10, 20));
        let lines = read_favorite_gifs_file("https://x.example/a.gif\nnot a link\n\nfile:///c");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].src, "https://x.example/a.gif");
    }
}
