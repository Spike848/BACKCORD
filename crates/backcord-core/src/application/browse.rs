//! Discord's Browse Channels for a Community server: every channel this
//! account sees, by category, each with a box ticked while its channel list
//! follows it, and each category with a switch that follows every channel in
//! it. It opens from the top of the server's channel list in place of a
//! conversation, as Discord's client opens it. Ticking a box follows the
//! channel and lists only the channels followed, turning Show All Channels
//! off; with none followed yet, every box shows ticked, and clearing one
//! follows all the others. The rows are kept only while it shows.

use super::*;

/// Browse Channels on screen, for the server navigated to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BrowseChannels {
    /// The server's id.
    pub server: String,
    /// Channels outside any category first, then each category's heading
    /// and its channels, in Discord's order.
    pub rows: Vec<BrowsedChannel>,
}

/// A channel or a category's heading in Browse Channels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BrowsedChannel {
    /// Its room id.
    pub id: String,
    pub name: String,
    /// What the channel is for, its first line as plain text, with whom and
    /// what it mentions by name.
    pub topic: String,
    /// The custom emoji in it.
    pub topic_emoji: Vec<chat::CustomEmoji>,
    pub kind: BrowsedKind,
    /// Its box is ticked, or a category's switch on.
    pub followed: bool,
    /// Followed through its category, which only unfollowing the category
    /// changes.
    pub by_category: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BrowsedKind {
    Category,
    #[default]
    Text,
    Announcement,
    Forum,
    Voice,
}

impl AppState {
    /// Whether a server's channel list opens Browse Channels: a Community
    /// server's, while Discord is connected.
    pub(super) fn offers_browse(&self, server: &str) -> bool {
        self.discord_online
            && self
                .servers
                .iter()
                .any(|known| known.id == server && known.community)
    }
}

impl Application {
    /// Opens Browse Channels for the server navigated to, a Community
    /// server, in place of its conversation.
    pub(super) fn open_browse(&mut self) -> Vec<Effect> {
        let Navigation::Server(server) = self.state.navigation.clone() else {
            return vec![];
        };
        if self.state.browse.is_some() || !self.state.offers_browse(&server) {
            return vec![];
        }
        let previous = self.state.place();
        let effects = self.deselect();
        self.state.boosts_page = None;
        self.state.browse = self
            .browse_rows(&server)
            .map(|rows| BrowseChannels { server, rows });
        if let Some(browse) = &self.state.browse
            && !self.state.nav_walking
        {
            self.state
                .record_visit(previous, &HistoryPlace::Browse(browse.server.clone()));
        }
        effects
    }

    /// Shows Discord's latest word on Browse Channels, or closes it when
    /// the server no longer offers it.
    #[cfg(feature = "discord")]
    pub(super) fn refresh_browse(&mut self) {
        let Some(server) = self
            .state
            .browse
            .as_ref()
            .map(|browse| browse.server.clone())
        else {
            return;
        };
        let rows = self
            .state
            .offers_browse(&server)
            .then(|| self.browse_rows(&server))
            .flatten();
        match rows {
            Some(rows) => {
                if let Some(browse) = self.state.browse.as_mut()
                    && browse.rows != rows
                {
                    browse.rows = rows;
                }
            }
            None => self.state.browse = None,
        }
    }

    /// Discord's markup `raw` from `server` as BACKCORD shows it, whom and
    /// what it mentions by name: a scheduled event's description, which
    /// the state keeps as written for its form.
    pub fn server_text(&self, server: &str, raw: &str) -> chat::Topic {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord
            && let Some((known, ..)) = self.discord_place(server)
        {
            return marked_up(&snapshot.names.read(), Some(known), raw);
        }
        let _ = server;
        chat::Topic {
            body: raw.to_owned(),
            ..chat::Topic::default()
        }
    }

    /// Discord's markup `raw` as a message of `guild`, or of a DM without
    /// one, shows it: whom and what it mentions by name, and its emoji.
    pub(super) fn shown_text(&self, guild: Option<&str>, raw: &str) -> chat::Topic {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let known =
                guild.and_then(|guild| snapshot.servers.iter().find(|server| server.id == guild));
            let known = known.map(|server| &*server.server);
            return marked_up(&snapshot.names.read(), known, raw);
        }
        let _ = guild;
        let (body, emoji) = chat::named_emoji(raw);
        chat::Topic {
            body,
            mentions: Vec::new(),
            emoji,
        }
    }

    /// A message's text `raw` as Discord has it, as BACKCORD shows it on a
    /// line of plain text: its emoji, whom and what it mentions and its
    /// times by name. For what is kept apart from the timeline, such as the
    /// message log; `guild` is its server's id, none for a DM's.
    pub fn written<'a>(&self, guild: Option<&str>, raw: &'a str) -> std::borrow::Cow<'a, str> {
        // Every tag starts so: most texts go as they are.
        if !raw.contains('<') {
            return raw.into();
        }
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let known =
                guild.and_then(|guild| snapshot.servers.iter().find(|server| server.id == guild));
            let known = known.map(|server| &*server.server);
            let shown = marked_up(&snapshot.names.read(), known, raw);
            return plain_names(shown).into();
        }
        let _ = guild;
        chat::named_emoji(raw).0.into()
    }

    /// A server's rows in Browse Channels: its channels this account sees,
    /// not threads, under their categories, in the order its channel list
    /// has them.
    fn browse_rows(&self, server: &str) -> Option<Vec<BrowsedChannel>> {
        #[cfg(feature = "discord")]
        {
            use backcord_discord::ready::Access;
            let (known, None, _) = self.discord_place(server)? else {
                return None;
            };
            let settings = &known.marks.notifications;
            let names = self.discord.as_ref()?.names.read();
            // Show All Channels on with none followed: Discord's client
            // shows every box ticked, as turning it off would follow them.
            let all = !settings.follows_only() && !settings.follows_any();
            let mut channels: Vec<_> = known
                .text_channels()
                .map(|channel| (false, channel))
                .chain(known.voice_channels().map(|channel| (true, channel)))
                .filter(|(_, channel)| channel.marks.access != Access::Hidden)
                .map(|(voice, channel)| (voice, channel.channel))
                .collect();
            channels.sort_by_cached_key(|(voice, channel)| {
                (
                    known.category_order(channel),
                    *voice,
                    channel.position,
                    channel.id.clone(),
                )
            });
            let mut rows = Vec::with_capacity(channels.len());
            let mut heading: Option<&str> = None;
            for (voice, channel) in channels {
                let category = channel
                    .parent
                    .as_deref()
                    .filter(|parent| known.categories.contains_key(*parent));
                let by_category = category.is_some_and(|category| settings.of(category).followed());
                if let Some(category) = category
                    && heading != Some(category)
                {
                    heading = Some(category);
                    rows.push(BrowsedChannel {
                        id: discord::room_id(&known.id, category),
                        name: known.categories[category].name.clone(),
                        topic: String::new(),
                        topic_emoji: Vec::new(),
                        kind: BrowsedKind::Category,
                        followed: all || by_category,
                        by_category: false,
                    });
                }
                let (topic, topic_emoji) = channel
                    .topic
                    .as_deref()
                    .map(|topic| {
                        chat::reply_snippet(
                            &names.render(Some(known), topic),
                            crate::discord_text::emoji_in(topic),
                        )
                    })
                    .unwrap_or_default();
                rows.push(BrowsedChannel {
                    id: discord::room_id(&known.id, &channel.id),
                    name: channel.name.clone(),
                    topic,
                    topic_emoji,
                    kind: if voice {
                        BrowsedKind::Voice
                    } else if channel.forum.is_some() {
                        BrowsedKind::Forum
                    } else if channel.announcement {
                        BrowsedKind::Announcement
                    } else {
                        BrowsedKind::Text
                    },
                    followed: all || by_category || settings.of(&channel.id).followed(),
                    by_category,
                });
            }
            Some(rows)
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = server;
            None
        }
    }

    /// Ticks a channel's box in Browse Channels, or a category's switch,
    /// or clears it, as Discord's client does: with Show All Channels on,
    /// it turns it off too, and with none followed yet, follows every
    /// channel this account sees but one cleared. The boxes change when
    /// Discord confirms it.
    pub(super) fn browse_follow(&self, room: String, follow: bool) -> Vec<Effect> {
        let Some(row) = self
            .state
            .browse
            .as_ref()
            .and_then(|browse| browse.rows.iter().find(|row| row.id == room))
        else {
            return vec![];
        };
        if row.followed == follow || row.by_category || !self.state.discord_online {
            return vec![];
        }
        #[cfg(feature = "discord")]
        if let Some((known, Some(channel), _)) = self.discord_place(&room) {
            use backcord_discord::ready::Access;
            let settings = &known.marks.notifications;
            if settings.follows_only() {
                let flags = settings.of(channel).follow_flags(follow);
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::FollowChannel { room, flags },
                ))];
            }
            let follow: Vec<(String, u64)> = if settings.follows_any() {
                vec![(
                    channel.to_owned(),
                    settings.of(channel).follow_flags(follow),
                )]
            } else {
                // Every channel but the one cleared; a category ticked
                // joins them.
                known
                    .text_channels()
                    .chain(known.voice_channels())
                    .filter(|known| known.marks.access != Access::Hidden && known.id != channel)
                    .map(|known| known.channel.id.as_str())
                    .chain(follow.then_some(channel))
                    .map(|id| (id.to_owned(), settings.of(id).follow_flags(true)))
                    .collect()
            };
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::ShowAllChannels {
                    server: discord::server_id(&known.id),
                    flags: settings.show_all_flags(false),
                    follow,
                },
            ))];
        }
        vec![]
    }
}

/// Discord's markup `raw` as BACKCORD shows it, by the names it knows.
#[cfg(feature = "discord")]
fn marked_up(
    names: &backcord_discord::message::Names,
    server: Option<&backcord_discord::ready::Server>,
    raw: &str,
) -> chat::Topic {
    let (body, mentions) = names.render_mentions(server, raw);
    chat::Topic {
        body,
        mentions: mentions
            .into_iter()
            .map(|mention| crate::discord_text::mentioned(server, mention, |_| None))
            .collect(),
        emoji: crate::discord_text::emoji_in(raw),
    }
}

/// A text for a line that reads no Markdown: a channel's name, escaped for
/// what does, is as it's typed.
#[cfg(feature = "discord")]
fn plain_names(shown: chat::Topic) -> String {
    mention::plain(&shown.body, &shown.mentions).into_owned()
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use super::*;

    #[test]
    fn a_plain_line_shows_channels_names_as_typed() {
        let server = backcord_discord::ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [],
            "channels": [{"id": "11", "type": 0, "name": "off-topic", "position": 0}],
        }))
        .unwrap();
        let names = backcord_discord::message::Names::default();
        let raw = "in <#11> \\- <#11>, <:pog:5>";
        let shown = marked_up(&names, Some(&server), raw);
        assert_eq!(shown.body, "in #off\\-topic \\- #off\\-topic, :pog:");
        assert_eq!(shown.emoji.len(), 1);
        assert_eq!(plain_names(shown), "in #off-topic \\- #off-topic, :pog:");
    }

    #[test]
    fn no_tag_shows_raw_and_an_edit_writes_each_back() {
        let names = backcord_discord::message::Names::default();
        let raw = "<#99> <@&98> <@$7> <id:guide> <id:linked-roles:5> <t:7:R> </role add:77>";
        let shown = marked_up(&names, None, raw);
        assert!(!shown.body.contains('<'), "{}", shown.body);
        assert_eq!(
            mention::as_typed(&shown.body, &shown.mentions, |_, _| true),
            raw
        );
        let emoji = marked_up(&names, None, "<:pog:5> <a:pog:7>");
        assert_eq!(emoji.body, ":pog: :pog~1:");
        assert_eq!(emoji.emoji[1].text, ":pog~1:");
    }
}
