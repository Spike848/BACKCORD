//! Forum channels, whose posts are threads, and what a list of their posts
//! shows of each: see <https://docs.discord.food/resources/channel> and
//! <https://docs.discord.food/topics/threads#forums>.

use serde_json::Value;

use crate::{message, ready};

/// A forum's channel type.
pub const GUILD_FORUM: u64 = 15;
/// A media channel's: a forum whose posts Discord's client shows as a
/// gallery, with the same fields.
pub const GUILD_MEDIA: u64 = 16;

/// A forum channel's flag that each post takes a tag.
const REQUIRE_TAG: u64 = 1 << 4;
/// A post's flag that it's pinned to the top of its forum.
const PINNED: u64 = 1 << 1;
/// Its `default_sort_order` that sorts posts by when they were made.
const CREATION_DATE: u64 = 1;
/// Its `default_forum_layout` that shows posts as tiles, and as a list.
const GALLERY: u64 = 2;
const LIST: u64 = 1;
/// Its `default_tag_setting` that shows only the posts with every tag
/// chosen, rather than any.
const MATCH_ALL: &str = "match_all";

/// What a forum channel has that a text channel doesn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Forum {
    /// The tags its posts may take, in the forum's order.
    pub tags: Vec<Tag>,
    /// Each post takes a tag.
    pub require_tag: bool,
    /// Its posts sort by when they were made, rather than by their latest
    /// message, as the forum's default sort order says.
    pub by_creation: bool,
    /// The emoji a post without reactions offers to react with.
    pub reaction: Option<Emoji>,
    /// Its posts show as a gallery of tiles rather than a list, as its
    /// default layout says; a media channel's always do.
    #[serde(default)]
    pub gallery: bool,
    /// Choosing several tags shows the posts with all of them, rather than
    /// with any, as its default tag setting says.
    #[serde(default)]
    pub match_all: bool,
}

/// A tag a forum's posts may take.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub emoji: Option<Emoji>,
    /// Only those who may manage threads give it.
    pub moderated: bool,
}

/// A Unicode emoji, or a custom one by id.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Emoji {
    Unicode(String),
    Custom {
        id: String,
        name: String,
        /// Whether it moves, which only a reaction says: a tag gives its id
        /// alone.
        #[serde(default)]
        animated: bool,
    },
}

impl Emoji {
    /// An emoji as a tag or a forum's default reaction carries it, by
    /// `emoji_id` and `emoji_name`.
    fn of_tag(value: &Value) -> Option<Self> {
        Self::parse(
            value["emoji_id"].as_str(),
            value["emoji_name"].as_str(),
            false,
        )
    }

    /// An emoji object, as a reaction carries it.
    fn of_reaction(emoji: &Value) -> Option<Self> {
        Self::parse(
            emoji["id"].as_str(),
            emoji["name"].as_str(),
            emoji["animated"] == true,
        )
    }

    fn parse(id: Option<&str>, name: Option<&str>, animated: bool) -> Option<Self> {
        match (id, name) {
            (Some(id), name) => Some(Self::Custom {
                id: id.to_owned(),
                name: name.unwrap_or_default().to_owned(),
                animated,
            }),
            (None, Some(name)) if !name.is_empty() => Some(Self::Unicode(name.to_owned())),
            _ => None,
        }
    }
}

/// What a forum or media channel object says of its posts; none for
/// another channel.
pub fn parse(channel: &Value) -> Option<Box<Forum>> {
    if !matches!(channel["type"].as_u64(), Some(GUILD_FORUM | GUILD_MEDIA)) {
        return None;
    }
    let tags = channel["available_tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tag| {
            Some(Tag {
                id: tag["id"].as_str()?.to_owned(),
                name: tag["name"].as_str().unwrap_or_default().to_owned(),
                emoji: Emoji::of_tag(tag),
                moderated: tag["moderated"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    Some(Box::new(Forum {
        tags,
        require_tag: channel["flags"].as_u64().unwrap_or_default() & REQUIRE_TAG != 0,
        by_creation: channel["default_sort_order"].as_u64() == Some(CREATION_DATE),
        reaction: Emoji::of_tag(&channel["default_reaction_emoji"]),
        gallery: channel["type"].as_u64() == Some(GUILD_MEDIA)
            || channel["default_forum_layout"].as_u64() == Some(GALLERY),
        match_all: channel["default_tag_setting"].as_str() == Some(MATCH_ALL),
    }))
}

/// What a forum's settings choose for its posts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Defaults {
    /// See [`Forum::reaction`], [`Forum::by_creation`] and
    /// [`Forum::gallery`].
    pub reaction: Option<Emoji>,
    pub by_creation: bool,
    pub gallery: bool,
    /// How many seconds each member waits between messages in a new post,
    /// its `default_thread_rate_limit_per_user`; the forum's own slowmode
    /// is between posts.
    pub post_slowmode: u32,
}

impl Defaults {
    /// A forum or media channel object's; none for another channel.
    pub fn of(channel: &Value) -> Option<Self> {
        let forum = parse(channel)?;
        Some(Self {
            reaction: forum.reaction,
            by_creation: forum.by_creation,
            gallery: forum.gallery,
            post_slowmode: channel["default_thread_rate_limit_per_user"]
                .as_u64()
                .and_then(|seconds| u32::try_from(seconds).ok())
                .unwrap_or_default(),
        })
    }

    /// Adds to `body`, of `PATCH /channels/{forum}`, what changes `was`
    /// into these.
    pub fn changes(&self, was: &Self, body: &mut Value) {
        if self.reaction != was.reaction {
            body["default_reaction_emoji"] = match &self.reaction {
                Some(Emoji::Custom { id, .. }) => {
                    serde_json::json!({"emoji_id": id, "emoji_name": null})
                }
                Some(Emoji::Unicode(name)) => {
                    serde_json::json!({"emoji_id": null, "emoji_name": name})
                }
                None => Value::Null,
            };
        }
        if self.by_creation != was.by_creation {
            body["default_sort_order"] = if self.by_creation { CREATION_DATE } else { 0 }.into();
        }
        if self.gallery != was.gallery {
            body["default_forum_layout"] = if self.gallery { GALLERY } else { LIST }.into();
        }
        if self.post_slowmode != was.post_slowmode {
            body["default_thread_rate_limit_per_user"] = self.post_slowmode.into();
        }
    }
}

/// A tag as a forum's settings send it: an existing one by its id, or a new
/// one without.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagEdit {
    pub id: Option<String>,
    pub name: String,
    pub moderated: bool,
    pub emoji: Option<Emoji>,
}

/// The body of `PATCH /channels/{forum}` that gives a forum these tags, in
/// this order, as Discord's client sends them: those left out are deleted,
/// and Discord gives the new ones ids. At most one of `emoji_id` and
/// `emoji_name` is set.
pub fn tags_body(tags: &[TagEdit]) -> Value {
    let tags: Vec<Value> = tags
        .iter()
        .map(|tag| {
            let (emoji_id, emoji_name) = match &tag.emoji {
                Some(Emoji::Custom { id, .. }) => (Some(id.as_str()), None),
                Some(Emoji::Unicode(name)) => (None, Some(name.as_str())),
                None => (None, None),
            };
            let mut body = serde_json::json!({
                "name": tag.name,
                "moderated": tag.moderated,
                "emoji_id": emoji_id,
                "emoji_name": emoji_name,
            });
            if let Some(id) = &tag.id {
                body["id"] = id.as_str().into();
            }
            body
        })
        .collect();
    serde_json::json!({ "available_tags": tags })
}

/// The tags a post's channel object gives it, by id.
pub fn applied_tags(thread: &Value) -> Vec<String> {
    thread["applied_tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Whether a post's channel object says it's pinned.
pub fn pinned(thread: &Value) -> bool {
    thread["flags"].as_u64().unwrap_or_default() & PINNED != 0
}

/// A post's first message, as its card in a forum shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Starter {
    /// Its author, by user id.
    pub author: String,
    /// Its text in Discord's markup, cut as a thread's newest message is.
    pub content: String,
    /// The reaction most given, and how many gave it, super reactions
    /// among them.
    pub reaction: Option<(Emoji, u64)>,
    /// Its first picture, from a file or an embed, at the size the
    /// card's thumbnail needs, and whether it's a spoiler.
    pub picture: Option<String>,
    pub spoiler: bool,
    /// What Discord marked that picture as showing.
    pub sensitive: message::Sensitive,
}

/// How large a thumbnail BACKCORD asks for: its card shows it at 72px.
const THUMBNAIL: u64 = 144;

impl Starter {
    /// A post's first message object; none without an author.
    pub fn of(message: &Value) -> Option<Self> {
        let recent = ready::Recent::of(message)?;
        let reaction = message["reactions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|reaction| {
                // `count` totals both kinds, super reactions with the rest.
                let count = reaction["count"].as_u64().unwrap_or(1);
                let burst = reaction["burst_count"].as_u64().unwrap_or_default();
                Some((Emoji::of_reaction(&reaction["emoji"])?, count, burst))
            })
            // As Discord's client picks it: the most given, then the most
            // super reactions; the first of equals.
            .rev()
            .max_by_key(|(_, count, burst)| (*count, *burst))
            .map(|(emoji, count, _)| (emoji, count));
        let file = message["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|file| {
                file["content_type"]
                    .as_str()
                    .is_some_and(|kind| kind.starts_with("image/"))
            })
            .map(|file| {
                let spoiler = file["filename"]
                    .as_str()
                    .is_some_and(|name| name.starts_with("SPOILER_"));
                (file, spoiler, message::Sensitive::of(file))
            });
        let embed = || {
            message["embeds"].as_array()?.iter().find_map(|embed| {
                let picture = &embed["image"];
                let picture = if picture.is_object() {
                    picture
                } else {
                    &embed["thumbnail"]
                };
                let marks = message::Sensitive::of(picture).or(message::Sensitive::of(embed));
                picture.is_object().then_some((picture, false, marks))
            })
        };
        let shown = file.or_else(embed).and_then(|(picture, spoiler, marks)| {
            let url = message::scaled_url(picture, THUMBNAIL, THUMBNAIL, false)?;
            Some((url, spoiler, marks))
        });
        Some(Self {
            author: recent.author,
            content: recent.content,
            reaction,
            spoiler: shown.as_ref().is_some_and(|(_, spoiler, _)| *spoiler),
            sensitive: shown
                .as_ref()
                .map(|(_, _, marks)| *marks)
                .unwrap_or_default(),
            picture: shown.map(|(url, ..)| url),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_forums_tags_and_defaults() {
        let forum = parse(&json!({
            "id": "1", "type": 15, "flags": 16, "default_sort_order": 1,
            "default_reaction_emoji": {"emoji_id": null, "emoji_name": "👍"},
            "available_tags": [
                {"id": "7", "name": "Bug", "moderated": false, "emoji_id": null, "emoji_name": "🐛"},
                {"id": "8", "name": "Staff", "moderated": true, "emoji_id": "9", "emoji_name": null},
                {"id": "10", "name": "Idea", "moderated": false, "emoji_id": null, "emoji_name": null},
            ],
        }))
        .unwrap();
        assert!(forum.require_tag && forum.by_creation && !forum.gallery);
        assert_eq!(forum.reaction, Some(Emoji::Unicode("👍".into())));
        let tags: Vec<_> = forum
            .tags
            .iter()
            .map(|tag| (tag.name.as_str(), tag.emoji.clone(), tag.moderated))
            .collect();
        assert_eq!(
            tags,
            [
                ("Bug", Some(Emoji::Unicode("🐛".into())), false),
                (
                    "Staff",
                    Some(Emoji::Custom {
                        id: "9".into(),
                        name: String::new(),
                        animated: false,
                    }),
                    true
                ),
                ("Idea", None, false),
            ]
        );
        assert!(parse(&json!({"id": "2", "type": 0})).is_none());
        let plain = parse(&json!({"id": "3", "type": 15})).unwrap();
        assert!(!plain.require_tag && !plain.by_creation && plain.reaction.is_none());
        let media = parse(&json!({"id": "4", "type": 16, "flags": 16})).unwrap();
        assert!(media.require_tag && media.gallery);
        let tiles = parse(&json!({"id": "5", "type": 15, "default_forum_layout": 2})).unwrap();
        assert!(tiles.gallery && !tiles.match_all);
        let all =
            parse(&json!({"id": "6", "type": 15, "default_tag_setting": "match_all"})).unwrap();
        assert!(all.match_all);
    }

    #[test]
    fn a_forums_defaults_send_only_what_changed() {
        let was = Defaults::of(&json!({
            "id": "1", "type": 15, "default_sort_order": null, "default_forum_layout": 0,
            "default_reaction_emoji": {"emoji_id": null, "emoji_name": "👍"},
            "default_thread_rate_limit_per_user": 5,
        }))
        .unwrap();
        assert_eq!(was.post_slowmode, 5);
        assert!(Defaults::of(&json!({"id": "2", "type": 0})).is_none());
        let sent = |now: &Defaults| {
            let mut body = json!({});
            now.changes(&was, &mut body);
            body
        };
        assert_eq!(sent(&was), json!({}));
        assert_eq!(
            sent(&Defaults {
                reaction: Some(Emoji::Custom {
                    id: "9".into(),
                    name: "idea".into(),
                    animated: false,
                }),
                by_creation: true,
                gallery: true,
                post_slowmode: 0,
            }),
            json!({
                "default_reaction_emoji": {"emoji_id": "9", "emoji_name": null},
                "default_sort_order": 1,
                "default_forum_layout": 2,
                "default_thread_rate_limit_per_user": 0,
            })
        );
        assert_eq!(
            sent(&Defaults {
                reaction: None,
                ..was.clone()
            }),
            json!({"default_reaction_emoji": null})
        );
    }

    #[test]
    fn tags_go_back_whole_with_their_ids_and_one_emoji() {
        let body = tags_body(&[
            TagEdit {
                id: Some("7".into()),
                name: "Bug".into(),
                moderated: false,
                emoji: Some(Emoji::Unicode("🐛".into())),
            },
            TagEdit {
                id: None,
                name: "Staff".into(),
                moderated: true,
                emoji: Some(Emoji::Custom {
                    id: "9".into(),
                    name: "staff".into(),
                    animated: false,
                }),
            },
        ]);
        assert_eq!(
            body,
            json!({"available_tags": [
                {"id": "7", "name": "Bug", "moderated": false, "emoji_id": null, "emoji_name": "🐛"},
                {"name": "Staff", "moderated": true, "emoji_id": "9", "emoji_name": null},
            ]})
        );
    }

    #[test]
    fn a_starter_shows_its_top_reaction_and_first_picture() {
        let starter = Starter::of(&json!({
            "id": "5", "channel_id": "5", "content": "Look at this",
            "author": {"id": "2", "username": "bob"},
            "reactions": [
                {"emoji": {"id": null, "name": "👀"}, "count": 2, "burst_count": 0},
                {"emoji": {"id": "6", "name": "party", "animated": true}, "count": 2, "burst_count": 1},
                {"emoji": {"id": null, "name": "🎉"}, "count": 2, "burst_count": 0},
            ],
            "attachments": [
                {"filename": "notes.txt", "content_type": "text/plain", "proxy_url": "https://media/notes.txt"},
                {"filename": "SPOILER_cat.png", "content_type": "image/png",
                 "proxy_url": "https://media/cat.png", "width": 600, "height": 300},
            ],
        }))
        .unwrap();
        assert_eq!(starter.author, "2");
        assert_eq!(starter.content, "Look at this");
        // Two each; of equals, the one with more super reactions.
        assert_eq!(
            starter.reaction,
            Some((
                Emoji::Custom {
                    id: "6".into(),
                    name: "party".into(),
                    animated: true,
                },
                2
            ))
        );
        assert_eq!(
            starter.picture.as_deref(),
            Some("https://media/cat.png?format=webp&quality=lossless&width=144&height=72")
        );
        assert!(starter.spoiler);
        let embedded = Starter::of(&json!({
            "id": "5", "content": "", "author": {"id": "2"},
            "reactions": [
                {"emoji": {"id": null, "name": "👀"}, "count": 1},
                {"emoji": {"id": null, "name": "🎉"}, "count": 1},
            ],
            "embeds": [{"thumbnail": {"proxy_url": "https://media/t.jpg", "width": 100, "height": 100}}],
        }))
        .unwrap();
        // The first of equals.
        assert_eq!(embedded.reaction, Some((Emoji::Unicode("👀".into()), 1)));
        assert_eq!(
            embedded.picture.as_deref(),
            Some("https://media/t.jpg?format=webp&width=100&height=100")
        );
        assert!(Starter::of(&json!({"id": "5", "content": "?"})).is_none());
    }

    #[test]
    fn reads_a_posts_tags_and_pin() {
        let post = json!({"id": "4", "flags": 2, "applied_tags": ["7", "8"]});
        assert_eq!(applied_tags(&post), ["7", "8"]);
        assert!(pinned(&post));
        assert!(!pinned(&json!({"flags": 0})));
        assert!(applied_tags(&json!({})).is_empty());
    }
}
