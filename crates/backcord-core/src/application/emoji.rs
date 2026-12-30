//! The emoji someone can use, their favourites and the reactions offered.

use super::*;

/// How many custom emoji's places are kept at once: more than the reactions
/// offered, and those counted that are gone, come to.
#[cfg(feature = "discord")]
const EMOJI_AT: usize = 256;

/// Where Discord's lists hold the custom emoji asked for by id, the server
/// and the emoji in it, and which they don't: the quick reactions ask on each
/// draw, and looked through every server's emoji each time. Only the place is
/// kept, for the snapshot it was found in, so whether one may be used is
/// worked out each time it's asked.
#[cfg(feature = "discord")]
#[derive(Default)]
pub(super) struct EmojiAt {
    /// The snapshot they're the places in. Held weakly: another can't be
    /// mistaken for it, and it goes once the lists let go of it.
    of: std::sync::Weak<backcord_discord::service::Snapshot>,
    at: HashMap<String, Option<(usize, usize)>>,
}

impl Application {
    /// Whether the Discord account has Nitro, which join sounds need.
    pub fn discord_nitro(&self) -> bool {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            return snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type > 0);
        }
        false
    }

    /// The server whose emoji this is, by its server id, when it is one's this
    /// account is in; an emoji's card names it.
    pub fn emoji_server(&self, id: &str) -> Option<String> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            return snapshot
                .servers
                .iter()
                .find(|server| server.emojis.iter().any(|emoji| emoji.id == id))
                .map(|server| discord::server_id(&server.id));
        }
        #[cfg(not(feature = "discord"))]
        let _ = id;
        None
    }

    /// Every custom emoji of every server the account is in, by server, the
    /// room's own server first, each saying whether this account may use it in
    /// the room it is looking at. The picker shows all of them, the ones it may
    /// not use greyed as Discord's does; everything else uses
    /// [`Application::usable_emoji`]. While Fake Nitro is on, every one is
    /// usable: those this account may not use go as links to their pictures.
    pub fn emoji_sets(&self) -> Vec<chat::EmojiSet> {
        self.emoji_sets_as(crate::extras::fake_nitro().on)
    }

    /// [`Application::emoji_sets`] for a reaction or a call's effect, which
    /// Fake Nitro's links can't be: each usable only when it really is.
    pub fn reaction_emoji_sets(&self) -> Vec<chat::EmojiSet> {
        self.emoji_sets_as(false)
    }

    /// [`Application::emoji_sets`], each usable with `fake` (Fake Nitro), or
    /// usable only when this account may really use it.
    pub(super) fn emoji_sets_as(&self, fake: bool) -> Vec<chat::EmojiSet> {
        self.emoji_sets_in(self.state.selected.as_deref(), fake)
    }

    /// [`Application::emoji_sets_as`] for a message going to `room`, the
    /// selected one or another: whether each emoji is usable there.
    pub(super) fn emoji_sets_in(&self, room: Option<&str>, fake: bool) -> Vec<chat::EmojiSet> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let here = room.and_then(discord::parse_room).map(|(guild, _)| guild);
            let nitro = snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type > 0);
            // Another server's emoji need Nitro, and in a server's channel
            // Use External Emojis too, as Discord's client has them.
            let external =
                nitro && self.may_use_external_in(room, chat::Permission::UseExternalEmojis);
            let mut servers: Vec<_> = snapshot.servers.iter().collect();
            servers.sort_by_key(|server| Some(server.id.as_str()) != here);
            return servers
                .into_iter()
                .map(|server| {
                    let ours = Some(server.id.as_str()) == here;
                    chat::EmojiSet {
                        id: server.id.clone(),
                        server: server.name.clone(),
                        icon: server.icon.clone(),
                        emoji: server
                            .emojis
                            .iter()
                            .filter(|emoji| emoji.available)
                            .map(|emoji| chat::CustomEmoji {
                                text: format!(":{}:", emoji.name),
                                id: emoji.id.clone(),
                                animated: emoji.animated,
                                usable: fake
                                    || if ours {
                                        nitro || !emoji.animated
                                    } else {
                                        external
                                    },
                                picture: backcord_discord::ready::custom_emoji(
                                    &emoji.id,
                                    emoji.animated,
                                    chat::EMOJI_PICTURE_SIZE,
                                ),
                            })
                            .collect(),
                    }
                })
                .filter(|set| !set.emoji.is_empty())
                .collect();
        }
        #[cfg(not(feature = "discord"))]
        let _ = (room, fake);
        vec![]
    }

    /// Emoji in the timeline and thread rows reported by the UI's viewports.
    /// Those reports already include their short scroll margins. Animation
    /// pins must not cover the entire loaded history: picker downloads could
    /// otherwise make off-screen message animations unevictable.
    pub fn visible_message_emoji(&self) -> impl Iterator<Item = &chat::CustomEmoji> {
        fn shown<'a>(messages: &'a [Arc<ChatMessage>], ids: &[String]) -> &'a [Arc<ChatMessage>] {
            visible_range(messages, ids).map_or(&[], |range| &messages[range])
        }
        let timeline = shown(&self.state.messages, &self.visible_messages);
        let aside = self
            .state
            .aside
            .as_ref()
            .map_or(&[][..], |aside| shown(&aside.messages, &self.aside_visible));
        timeline
            .iter()
            .chain(aside)
            .flat_map(|message| message.all_emoji())
    }

    /// The custom emoji among `ids`, as [`Application::emoji_sets`] has them,
    /// each saying whether this account may use it in the selected room, made
    /// for those alone: the picker asks for the ones near what it shows each
    /// time a row scrolls in, and making every server's emoji for that cost
    /// more than the scroll did.
    pub fn emoji_by_id(&self, ids: &HashSet<&str>) -> Vec<chat::CustomEmoji> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            if ids.is_empty() {
                return Vec::new();
            }
            let here = self
                .state
                .selected
                .as_deref()
                .and_then(discord::parse_room)
                .map(|(guild, _)| guild);
            let nitro = snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type > 0);
            let fake = crate::extras::fake_nitro().on;
            return snapshot
                .servers
                .iter()
                .flat_map(|server| {
                    let ours = Some(server.id.as_str()) == here;
                    server
                        .emojis
                        .iter()
                        .filter(|emoji| emoji.available && ids.contains(emoji.id.as_str()))
                        .map(move |emoji| (emoji, fake || nitro || (ours && !emoji.animated)))
                })
                .map(|(emoji, usable)| chat::CustomEmoji {
                    text: format!(":{}:", emoji.name),
                    id: emoji.id.clone(),
                    animated: emoji.animated,
                    usable,
                    picture: backcord_discord::ready::custom_emoji(
                        &emoji.id,
                        emoji.animated,
                        chat::EMOJI_PICTURE_SIZE,
                    ),
                })
                .collect();
        }
        #[cfg(not(feature = "discord"))]
        let _ = ids;
        Vec::new()
    }

    /// The custom emoji this account may use in the selected room, the room's
    /// own server's first: with Nitro every server's, and without it only
    /// that server's, none animated; with Fake Nitro every one. Those
    /// [`Application::emoji_sets`] says are usable, in its order, borrowed: a
    /// `:name` being typed looks through them on each key.
    pub fn usable_emoji(&self) -> impl Iterator<Item = crate::emoji::Usable<'_>> {
        #[cfg(feature = "discord")]
        {
            self.discord.iter().flat_map(move |snapshot| {
                let room = self.state.selected.as_deref();
                let here = room.and_then(discord::parse_room).map(|(guild, _)| guild);
                let fake = crate::extras::fake_nitro().on;
                let nitro = self.discord_nitro();
                let external =
                    nitro && self.may_use_external_in(room, chat::Permission::UseExternalEmojis);
                let mut servers: Vec<_> = snapshot.servers.iter().collect();
                servers.sort_by_key(|server| Some(server.id.as_str()) != here);
                servers.into_iter().flat_map(move |server| {
                    let ours = Some(server.id.as_str()) == here;
                    server
                        .emojis
                        .iter()
                        .filter(move |emoji| {
                            let usable = if ours {
                                nitro || !emoji.animated
                            } else {
                                external
                            };
                            emoji.available && (fake || usable)
                        })
                        .map(move |emoji| crate::emoji::Usable {
                            name: emoji.name.trim_matches(':'),
                            id: &emoji.id,
                            animated: emoji.animated,
                            server: &server.name,
                        })
                })
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            std::iter::empty()
        }
    }

    /// The server and the emoji Discord's lists hold under `id`, the place
    /// found once for each snapshot (see [`EmojiAt`]).
    #[cfg(feature = "discord")]
    fn emoji_place<'a>(
        &self,
        snapshot: &'a Arc<backcord_discord::service::Snapshot>,
        id: &str,
    ) -> Option<(
        &'a backcord_discord::ready::Server,
        &'a backcord_discord::ready::Emoji,
    )> {
        let mut known = self
            .emoji_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !std::ptr::eq(known.of.as_ptr(), Arc::as_ptr(snapshot)) {
            known.at.clear();
            known.of = Arc::downgrade(snapshot);
        }
        let place = if let Some(place) = known.at.get(id) {
            *place
        } else {
            let place = snapshot
                .servers
                .iter()
                .enumerate()
                .find_map(|(server, held)| {
                    let emoji = held.emojis.iter().position(|emoji| emoji.id == id)?;
                    Some((server, emoji))
                });
            if known.at.len() >= EMOJI_AT {
                known.at.clear();
            }
            known.at.insert(id.to_owned(), place);
            place
        };
        let (server, emoji) = place?;
        let server: &backcord_discord::ready::Server = snapshot.servers.get(server)?;
        Some((server, server.emojis.get(emoji)?))
    }

    /// The custom emoji `id` as [`Application::emoji_by_id`] gives it, for
    /// what asks for a few on each draw.
    pub fn known_emoji(&self, id: &str) -> Option<chat::CustomEmoji> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let (server, emoji) = self.emoji_place(snapshot, id)?;
            let here = self
                .state
                .selected
                .as_deref()
                .and_then(discord::parse_room)
                .map(|(guild, _)| guild);
            let ours = Some(server.id.as_str()) == here;
            return emoji.available.then(|| chat::CustomEmoji {
                text: format!(":{}:", emoji.name),
                id: emoji.id.clone(),
                animated: emoji.animated,
                usable: crate::extras::fake_nitro().on
                    || self.discord_nitro()
                    || (ours && !emoji.animated),
                picture: backcord_discord::ready::custom_emoji(
                    &emoji.id,
                    emoji.animated,
                    chat::EMOJI_PICTURE_SIZE,
                ),
            });
        }
        #[cfg(not(feature = "discord"))]
        let _ = id;
        None
    }

    /// Whether this account may react here with the custom emoji `id`: one
    /// a server it's in still has, the open room's own unless it moves, any
    /// other with Nitro where external emoji are allowed. Fake Nitro's links
    /// can't be reactions.
    fn may_react_with(&self, id: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let room = self.state.selected.as_deref();
            let here = room.and_then(discord::parse_room).map(|(guild, _)| guild);
            let nitro = self.discord_nitro();
            return self
                .emoji_place(snapshot, id)
                .is_some_and(|(server, emoji)| {
                    emoji.available
                        && if Some(server.id.as_str()) == here {
                            nitro || !emoji.animated
                        } else {
                            nitro
                                && self
                                    .may_use_external_in(room, chat::Permission::UseExternalEmojis)
                        }
                });
        }
        #[cfg(not(feature = "discord"))]
        let _ = id;
        false
    }

    /// The `count` reactions this device adds most, then the defaults;
    /// without the custom emoji this account can't react with here.
    pub fn frequent_reactions(&self, count: usize) -> Vec<String> {
        let discord = self
            .state
            .selected
            .as_deref()
            .is_some_and(|room| Network::of(room) == Network::Discord);
        // A custom emoji's key is its name and id, `name:id`. A name alone,
        // `:name:`, as clicks on reactions were once counted, is none Discord
        // takes.
        let usable = |key: &str| match key.rsplit_once(':') {
            Some((name, "")) if discord && name.starts_with(':') => false,
            Some((_, id)) if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) => {
                self.may_react_with(id)
            }
            _ => true,
        };
        // The most used first, and by name of those used alike: only the few
        // taken are put in order, as each draw of the hover bar asks.
        let mut used: std::collections::BinaryHeap<_> = self
            .reaction_uses
            .iter()
            .map(|(key, count)| (*count, std::cmp::Reverse(key.as_str())))
            .collect();
        let mut frequent: Vec<String> = Vec::with_capacity(count);
        for key in std::iter::from_fn(|| used.pop())
            .map(|(_, std::cmp::Reverse(key))| key)
            .chain(DEFAULT_REACTIONS)
        {
            if frequent.len() == count {
                break;
            }
            if !frequent.iter().any(|known| known == key) && usable(key) {
                frequent.push(key.to_owned());
            }
        }
        frequent
    }

    /// An emoji's star: puts it among the Discord account's favourites, last,
    /// or takes it out, as Discord's client does, which keeps at most
    /// [`backcord_discord::frecency::MOST_FAVORITE_EMOJIS`]; every client of the
    /// account shares them. Before Discord's list came, or after it failed to,
    /// nothing is written: the list is asked for again.
    #[cfg(feature = "discord")]
    pub(super) fn favorite_emoji(&mut self, name: String) -> Vec<Effect> {
        if name.is_empty() || self.state.preview {
            return vec![];
        }
        if !self.state.discord_emojis.favorites_came {
            self.state.notice =
                Some("Your favourite emoji are still loading. Try again in a moment.".into());
            return self.load_favorite_emojis();
        }
        let favorites = &mut self.state.discord_emojis.favorites;
        // The star shows lit for an emoji kept by any of its names, or in a
        // skin tone, so it takes out every one of them.
        let before = favorites.len();
        favorites.retain(|known| !crate::emoji::same_favorite(known, &name));
        if favorites.len() == before {
            if before >= backcord_discord::frecency::MOST_FAVORITE_EMOJIS {
                self.state.notice = Some(format!(
                    "You can have up to {} favourite emoji.",
                    backcord_discord::frecency::MOST_FAVORITE_EMOJIS
                ));
                return vec![];
            }
            favorites.push(name);
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SetFavoriteEmojis(favorites.clone()),
        ))]
    }

    #[cfg(not(feature = "discord"))]
    #[cfg_attr(
        not(feature = "discord"),
        allow(
            clippy::needless_pass_by_ref_mut,
            reason = "builds with Discord change it"
        )
    )]
    pub(super) fn favorite_emoji(&mut self, _name: String) -> Vec<Effect> {
        vec![]
    }
}
