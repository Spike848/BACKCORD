//! Pictures in memory: asking for them, keeping them and letting go of
//! those no longer on screen.

use super::*;

/// The still a moving avatar, icon, decoration or nameplate plays over,
/// by its address: the moving one stays while that does, rather than
/// stopping to be fetched again.
fn still_of(url: &str) -> Option<String> {
    if let Some(base) = url.strip_suffix("/animated") {
        return url
            .contains("/collectibles-shop/")
            .then(|| format!("{base}/static"));
    }
    url.contains("&animated=true")
        .then(|| url.replace("&animated=true", ""))
}

impl Application {
    /// Whether the picture at `url` was asked for and hasn't been let go
    /// of: a UI asks only for what this says no to, and what came and went
    /// since is asked for again as it shows.
    pub fn picture_requested(&self, url: &str) -> bool {
        self.requested_pictures.contains(url)
    }

    /// Whether the picture at `url` is to be asked for: it isn't here, nor on
    /// its way, or it moves and its file went since, so it stands still.
    pub fn lacks_picture(&self, url: &str) -> bool {
        match self.state.pictures.get(url) {
            Some(picture) => picture.lost(),
            None => !self.picture_requested(url),
        }
    }

    /// Whether, with `coming` more, the pictures kept are so many that those
    /// off screen go: a window then says first what it shows
    /// ([`Self::window_shows`]).
    pub fn pictures_crowded(&self, coming: usize) -> bool {
        self.state.pictures.len() - self.emoji_pictures + coming
            > KEPT_PICTURES.max(2 * self.pictures_kept)
            // Said a little ahead, as how large the coming ones are isn't
            // known.
            || self.picture_bytes > KEPT_PICTURE_BYTES / 4 * 3
    }

    /// Whether the custom emoji's pictures take so much that those nothing
    /// shows should go, as they do when the emoji picker closes
    /// ([`Action::KeepEmojiPictures`]). While one is open it says itself
    /// which stay.
    pub fn emoji_crowded(&self) -> bool {
        self.emoji_bytes > KEPT_EMOJI_BYTES.max(2 * self.emoji_bytes_kept)
    }

    /// Lets a profile effect's, frame's or moving banner's pictures go with
    /// its card, rather than with the next trim: each is about the size of
    /// the card, as much as a few hundred avatars.
    fn let_go_of_effect_pictures(&mut self) {
        if self.effect_pictures.is_empty() {
            return;
        }
        let state = &self.state;
        let views = || state.profile.iter().chain(&state.panel_profile);
        let mut shown: Vec<&str> = views()
            .filter_map(|view| view.profile.effect.as_deref())
            .filter_map(|sku| {
                state
                    .profile_effects
                    .iter()
                    .find(|effect| effect.sku == sku)
            })
            .flat_map(|effect| effect.pictures())
            .collect();
        shown.extend(
            views().flat_map(|view| view.profile.frame.iter().map(|layer| layer.src.as_str())),
        );
        let mut banners: Vec<String> = views()
            .filter_map(|view| view.profile.banner.as_deref())
            .filter_map(chat::moving_banner)
            .collect();
        // The account's own card, in its popover, plays its effect and
        // shows its frame and moving banner.
        let account = state.account_profile.as_deref();
        shown.extend(
            account
                .and_then(|profile| profile.effect.as_deref())
                .and_then(|sku| {
                    state
                        .profile_effects
                        .iter()
                        .find(|effect| effect.sku == sku)
                })
                .into_iter()
                .flat_map(|effect| effect.pictures()),
        );
        shown.extend(
            account
                .into_iter()
                .flat_map(|profile| profile.frame.iter().map(|layer| layer.src.as_str())),
        );
        banners.extend(
            account
                .and_then(|profile| profile.banner.as_deref())
                .and_then(chat::moving_banner),
        );
        // The profile editor's preview, and its tile, wear the profile's
        // frame and effect, and show its moving banner: a server's own, or
        // the main profile's.
        let own = state
            .profile_editor
            .as_ref()
            .and_then(|editor| editor.profile.as_ref());
        banners.extend(
            own.and_then(|own| own.banner.as_deref())
                .and_then(chat::moving_banner),
        );
        let editing = own.map(|own| &own.fallback);
        shown.extend(
            editing
                .and_then(|profile| profile.effect.as_deref())
                .and_then(|sku| {
                    state
                        .profile_effects
                        .iter()
                        .find(|effect| effect.sku == sku)
                })
                .into_iter()
                .flat_map(|effect| effect.pictures()),
        );
        shown.extend(
            editing
                .into_iter()
                .flat_map(|profile| profile.frame.iter().map(|layer| layer.src.as_str())),
        );
        banners.extend(
            editing
                .and_then(|profile| profile.banner.as_deref())
                .and_then(chat::moving_banner),
        );
        // The effect chosen for the editor's preview plays there.
        shown.extend(
            state
                .profile_editor
                .as_ref()
                .and_then(|editor| match &editor.chosen {
                    Some((crate::chat::CollectibleKind::Effect, Some(sku))) => Some(sku),
                    _ => None,
                })
                .and_then(|sku| {
                    state
                        .profile_effects
                        .iter()
                        .find(|effect| &effect.sku == sku)
                })
                .into_iter()
                .flat_map(|effect| effect.pictures()),
        );
        // The editor's choice of collectibles draws its frames whole: those
        // it asked for stay while it's loaded.
        if let Some(crate::chat::Wardrobe::Loaded { owned, shop }) =
            state.profile_editor.as_ref().map(|editor| &editor.wardrobe)
        {
            shown.extend(owned.iter().chain(shop).flat_map(|item| {
                let still = item.effect.iter().filter_map(|it| it.still.as_deref());
                item.frame
                    .iter()
                    .map(|layer| layer.src.as_str())
                    .chain(still)
            }));
        }
        // A profile frame's picture on the Shop's card is one of its layers.
        shown.extend(state.shop.pictures(state.shop_shown()));
        // The open server's moving banner tops its channel list, not a card:
        // let go of, it was asked for again at once, and downloaded again,
        // every few seconds.
        banners.extend(open_server_banners(state));
        let (kept, gone): (Vec<String>, Vec<String>) = std::mem::take(&mut self.effect_pictures)
            .into_iter()
            .partition(|url| shown.contains(&url.as_str()) || banners.contains(url));
        self.effect_pictures = kept;
        for url in &gone {
            self.state.pictures.remove(url);
            self.requested_pictures.remove(url);
        }
        if !gone.is_empty() {
            self.state.picture_changes += 1;
        }
    }

    /// Lets go of the Shop's pictures, but those shown elsewhere, as soon as
    /// the Shop and its dialogs close, rather than with the next trim: a
    /// catalog holds hundreds, and each may have been scrolled past.
    fn let_go_of_shop_pictures(&mut self) -> Vec<Effect> {
        let shown = self.state.shop_shown();
        let was = std::mem::replace(&mut self.shop_pictured, shown);
        if shown || !was {
            return vec![];
        }
        let gone = self.state.shop.every_picture().collect();
        self.state.shop.forget_late();
        self.let_go_or_call_off(gone)
    }

    /// Lets go of the pictures at `urls` now, but those on screen.
    pub(super) fn let_go_unless_shown(&mut self, urls: Vec<String>) {
        if urls.is_empty() {
            return;
        }
        let timeline = nearby_timeline(&self.state.messages, &self.visible_messages, false);
        let elsewhere: HashSet<&str> = pictures_on_screen(&self.state, timeline, true, true)
            .chain(self.effect_pictures.iter().map(String::as_str))
            .collect();
        let gone: Vec<String> = urls
            .into_iter()
            .filter(|url| !elsewhere.contains(url.as_str()))
            .collect();
        let mut went = false;
        for url in &gone {
            went |= self.state.pictures.remove(url).is_some();
            self.requested_pictures.remove(url);
        }
        if went {
            self.state.picture_changes += 1;
        }
    }

    /// Lets go of the pictures at `urls` now, but those on screen, and calls
    /// off the downloads of those that haven't come: nothing will show them.
    pub(super) fn let_go_or_call_off(&mut self, urls: Vec<String>) -> Vec<Effect> {
        let mut called_off: Vec<String> = urls
            .iter()
            .filter(|url| {
                self.requested_pictures.contains(*url) && !self.state.pictures.contains_key(*url)
            })
            .cloned()
            .collect();
        self.let_go_unless_shown(urls);
        // One shown elsewhere too is still waited for.
        called_off.retain(|url| !self.requested_pictures.contains(url));
        self.let_go_emoji.extend(called_off.iter().cloned());
        Self::call_off_pictures(called_off)
    }

    /// The pictures asked for that never came are asked for again: one asked
    /// of a backend that was ending, or before Discord was linked, was lost,
    /// and the account's own avatar stayed missing after a switch.
    pub(super) fn ask_pictures_again(&mut self) {
        let pictures = &self.state.pictures;
        self.requested_pictures
            .retain(|url| pictures.contains_key(url));
        self.pictured_timeline = Arc::default();
        self.pictured_aside = Arc::default();
        self.pictured_rooms = None;
    }

    /// Asks for the server icons and avatars on screen that weren't asked
    /// for before; see [`pictures_on_screen`]. The timeline, which can hold
    /// thousands of messages, and the rooms in scope, which can be thousands
    /// of channels, are gone through only when they changed: this runs on
    /// every event.
    pub(super) fn request_pictures(&mut self) -> Vec<Effect> {
        self.let_go_of_effect_pictures();
        let mut effects = self.let_go_of_shop_pictures();
        let state = &self.state;
        let rooms_changed =
            !self
                .pictured_rooms
                .as_ref()
                .is_some_and(|(changes, navigation, selected)| {
                    *changes == state.list_changes
                        && *navigation == state.navigation
                        && *selected == state.selected
                });
        let timeline = if Arc::ptr_eq(&self.pictured_timeline, &state.messages) {
            &[][..]
        } else {
            visible_range(&state.messages, &self.visible_messages)
                .map_or(&[][..], |range| &state.messages[range])
        };
        let mut wanted = Vec::new();
        // Each asked for once, and no longer let go of.
        let (requested, let_go_emoji) = (&mut self.requested_pictures, &mut self.let_go_emoji);
        let mut ask = |url: &str| {
            if !requested.contains(url) {
                requested.insert(url.to_owned());
                let_go_emoji.remove(url);
                wanted.push(url.to_owned());
            }
        };
        // Virtualized UI rows request their own avatars; this covers profiles,
        // calls and the custom emoji in nearby messages.
        pictures_on_screen(state, timeline, false, rooms_changed).for_each(&mut ask);
        self.pictured_timeline = self.state.messages.clone();
        if rooms_changed {
            self.pictured_rooms = Some((
                self.state.list_changes,
                self.state.navigation.clone(),
                self.state.selected.clone(),
            ));
        }
        // The thread beside is short, and shows its custom emoji whole.
        if let Some(aside) = &self.state.aside
            && !Arc::ptr_eq(&self.pictured_aside, &aside.messages)
        {
            pictures_on_screen(state, &aside.messages, false, false).for_each(&mut ask);
            self.pictured_aside = aside.messages.clone();
        }
        if !wanted.is_empty() {
            effects.push(Effect::Backend(Command::Discord(DiscordCommand::Pictures(
                wanted,
            ))));
        }
        effects
    }

    /// Lets go of the custom emoji pictures in memory, but those the messages
    /// on screen and a short scroll away show, the thread beside and the
    /// topic: the picker that asked for the rest closed, the disk cache keeps
    /// them all, and its next look reads them from there. So an account's
    /// emoji cost memory only while they are looked at. The pictures asked for
    /// are forgotten with them, so a look asks again rather than showing
    /// nothing. One is 16 KB decoded.
    pub(super) fn unload_emoji_pictures(&mut self) -> Vec<Effect> {
        let (went, called_off) = self.unload_emoji_pictures_but(&HashSet::new());
        if went {
            self.state.picture_changes += 1;
        }
        Self::call_off_pictures(called_off)
    }

    /// The custom emoji pictures the open picker holds that aren't among
    /// `keep`, the ones near what it shows, nor shown elsewhere, let go of
    /// as it scrolls: an account's emoji cost memory only as far as the picker
    /// asks for ahead, however far it scrolled. Nothing on screen changes, so
    /// nothing is laid out again.
    pub(super) fn keep_emoji_pictures(&mut self, keep: Vec<String>) -> Vec<Effect> {
        let keep: HashSet<String> = keep.into_iter().collect();
        let (_, called_off) = self.unload_emoji_pictures_but(&keep);
        Self::call_off_pictures(called_off)
    }

    /// Fetches custom emoji pictures to disk once per URL this session, at
    /// startup and when the picker opens. The fetcher leaves out those the
    /// disk already has, which it asks off the window's thread; a partially
    /// populated cache must not prevent the rest of the account's emoji from
    /// being fetched.
    #[cfg_attr(
        not(feature = "discord"),
        allow(
            clippy::needless_pass_by_ref_mut,
            reason = "builds with Discord change it"
        )
    )]
    pub(super) fn cache_emoji_pictures(&mut self) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        {
            let urls: Vec<String> = self
                .likely_emoji_pictures()
                .into_iter()
                .filter(|url| !url.is_empty() && self.emoji_prefetched.insert(url.clone()))
                .collect();
            if !urls.is_empty() {
                tracing::info!(pictures = urls.len(), "prefetching custom emoji pictures");
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::PrefetchPictures(urls),
                ))];
            }
        }
        Vec::new()
    }

    /// The custom emoji pictures likely to show soon: the account's
    /// favourites and those it uses most, and the open server's own. Every
    /// server's at once came to thousands, more than the picture cache
    /// holds, so they pushed out the avatars and icons the window shows,
    /// which then downloaded again; the rest come as a picker or a message
    /// shows them.
    #[cfg(feature = "discord")]
    fn likely_emoji_pictures(&self) -> Vec<String> {
        /// Of those used most, how many are fetched ahead.
        const MOST_USED: usize = 64;
        let lists = &self.state.discord_emojis;
        let ids: HashSet<&str> = lists
            .favorites
            .iter()
            .chain(lists.frequent.iter().take(MOST_USED))
            .chain(lists.reactions.iter().take(MOST_USED))
            .map(|key| key.rsplit_once(':').map_or(key.as_str(), |(_, id)| id))
            .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
            .collect();
        let mut urls: Vec<String> = self
            .emoji_by_id(&ids)
            .into_iter()
            .map(|emoji| emoji.picture)
            .collect();
        let here = self
            .state
            .selected
            .as_deref()
            .and_then(discord::parse_room)
            .map(|(guild, _)| guild);
        if let Some(server) = self
            .discord
            .as_ref()
            .zip(here)
            .and_then(|(snapshot, here)| snapshot.servers.iter().find(|server| server.id == here))
        {
            urls.extend(
                server
                    .emojis
                    .iter()
                    .filter(|emoji| emoji.available)
                    .map(|emoji| {
                        backcord_discord::ready::custom_emoji(
                            &emoji.id,
                            emoji.animated,
                            chat::EMOJI_PICTURE_SIZE,
                        )
                    }),
            );
        }
        urls
    }

    /// Lets go of the custom emoji pictures but `keep` and those shown
    /// elsewhere; see [`Application::unload_emoji_pictures`]. Says whether
    /// any went, and gives the ones asked for that hadn't come.
    fn unload_emoji_pictures_but(&mut self, keep: &HashSet<String>) -> (bool, Vec<String>) {
        let timeline = nearby_timeline(&self.state.messages, &self.visible_messages, true);
        let aside = self
            .state
            .aside
            .as_ref()
            .map_or(&[][..], |aside| aside.messages.as_slice());
        // The reactions a message's hover bar and menu offer, which draw
        // their pictures too.
        let frequent = self.frequent_reactions(4);
        let frequent: Vec<String> = self
            .emoji_by_id(
                &frequent
                    .iter()
                    .filter_map(|key| key.rsplit_once(':').map(|(_, id)| id))
                    .collect(),
            )
            .into_iter()
            .map(|emoji| emoji.picture)
            .collect();
        let shown: HashSet<&str> = timeline
            .iter()
            .chain(aside)
            .flat_map(|message| message.all_emoji())
            .chain(self.state.topic.iter().flat_map(|topic| &topic.emoji))
            .map(|emoji| emoji.picture.as_str())
            .chain(frequent.iter().map(String::as_str))
            .collect();
        let kept = |url: &String| {
            !is_custom_emoji(url) || shown.contains(url.as_str()) || keep.contains(url)
        };
        let before = self.state.pictures.len();
        self.state.pictures.retain(|url, _| kept(url));
        // Those asked for and not come are called off, and not kept if they
        // come all the same: nothing will show them.
        let pictures = &self.state.pictures;
        let called_off: Vec<String> = self
            .requested_pictures
            .iter()
            .filter(|url| !kept(url) && !pictures.contains_key(*url))
            .cloned()
            .collect();
        self.requested_pictures.retain(|url| kept(url));
        self.let_go_emoji.extend(called_off.iter().cloned());
        self.emoji_pictures = self
            .state
            .pictures
            .keys()
            .filter(|url| is_custom_emoji(url))
            .count();
        self.emoji_bytes = self
            .state
            .pictures
            .iter()
            .filter(|(url, _)| is_custom_emoji(url))
            .map(|(_, picture)| picture.bytes())
            .sum();
        self.emoji_bytes_kept = self.emoji_bytes;
        (self.state.pictures.len() != before, called_off)
    }

    /// Calls off the downloads of `urls`, which nothing will show.
    fn call_off_pictures(urls: Vec<String>) -> Vec<Effect> {
        if urls.is_empty() {
            return Vec::new();
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::CancelPictures(urls),
        ))]
    }

    /// Keeps a picture that arrived, and once more than [`KEPT_PICTURES`]
    /// have, or [`KEPT_PICTURE_BYTES`] of them, forgets those off screen,
    /// which are asked for again when they show. So that pictures on screen don't make it go through them each
    /// time one arrives, it waits for twice as many as it kept last. Custom
    /// emoji stay: the emoji picker asks for hundreds at once, and they're
    /// small. They don't count towards when the others go, or the emoji of a
    /// few servers would let thousands of avatars pile up.
    pub(super) fn keep_picture(&mut self, url: String, picture: Arc<Picture>) {
        // A custom emoji the picker let go of before it came shows nowhere.
        if self.let_go_emoji.remove(&url) {
            return;
        }
        let emoji = is_custom_emoji(&url);
        // A card's own large pictures go with it.
        if url.ends_with(chat::EFFECT_PICTURE)
            || url.ends_with(chat::PREVIEW_EFFECT_PICTURE)
            || chat::is_frame_layer(&url)
            || (url.contains("/banners/")
                && (url.contains(".gif?") || url.contains("animated=true")))
        {
            self.effect_pictures.push(url.clone());
        }
        // With those before this one, which the window had time to say what
        // it shows since.
        let heavy = self.picture_bytes > KEPT_PICTURE_BYTES;
        let bytes = picture.bytes();
        if emoji {
            self.emoji_bytes += bytes;
        } else {
            self.picture_bytes += bytes;
        }
        // One that takes another's place counts for it.
        match self.state.pictures.insert(url, picture) {
            Some(before) => {
                let counted = if emoji {
                    &mut self.emoji_bytes
                } else {
                    &mut self.picture_bytes
                };
                *counted = counted.saturating_sub(before.bytes());
            }
            None if emoji => self.emoji_pictures += 1,
            None => {}
        }
        self.state.picture_changes += 1;
        let others = self.state.pictures.len() - self.emoji_pictures;
        if others <= KEPT_PICTURES.max(2 * self.pictures_kept) && !heavy {
            return;
        }
        self.let_go_off_screen();
    }

    /// Forgets the pictures nothing on screen shows, but custom emoji's.
    pub(super) fn let_go_off_screen(&mut self) {
        self.picture_bytes = 0;
        let aside = self
            .state
            .aside
            .as_ref()
            .map(|aside| aside.messages.as_slice());
        // Of a timeline, the rows on screen and those a short scroll away:
        // one that follows a busy channel can hold thousands, each with
        // someone else's avatar.
        let timeline = nearby_timeline(&self.state.messages, &self.visible_messages, true);
        // The open server's roles' pictures, which its roles menu shows.
        let roles = self
            .state
            .selected
            .as_deref()
            .map(|place| self.server_roles(place))
            .unwrap_or_default();
        let shown: HashSet<String> = pictures_on_screen(&self.state, timeline, true, true)
            .chain(
                aside
                    .into_iter()
                    .flat_map(|aside| pictures_on_screen(&self.state, aside, true, false)),
            )
            .chain(roles.iter().filter_map(|role| role.icon.as_deref()))
            .chain(
                self.state
                    .media_wall
                    .iter()
                    .flat_map(|wall| wall.near.iter().map(String::as_str)),
            )
            .map(str::to_owned)
            .collect();
        // A card's or the open server's large pictures go with them; see
        // [`Application::let_go_of_effect_pictures`].
        let large = &self.effect_pictures;
        let window = &self.window_pictures;
        let kept = |url: &String| {
            shown.contains(url)
                || window.contains(url)
                || is_custom_emoji(url)
                || large.contains(url)
                || still_of(url).is_some_and(|still| shown.contains(&still))
        };
        self.state.pictures.retain(|url, _| kept(url));
        self.requested_pictures.retain(|url| kept(url));
        self.pictures_kept = self.state.pictures.len() - self.emoji_pictures;
    }

    /// Asks for the pictures a picker draws that are not on screen.
    pub(super) fn wanted_pictures(&self, urls: Vec<String>) -> Vec<Effect> {
        // What the window has needs no asking; one that failed is asked for
        // again the next time a picker lays its rail out, rather than staying
        // missing for the session.
        let urls: Vec<String> = urls
            .into_iter()
            .filter(|url| !url.is_empty() && !self.state.pictures.contains_key(url))
            .collect();
        if urls.is_empty() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Pictures(
            urls,
        )))]
    }
}
