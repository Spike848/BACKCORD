//! A server's channels, their permissions, threads and forum posts.

use super::*;

/// A page of a channel's list of threads, in the order Discord gave it:
/// each has [`ready::Channel::thread`], and its access set, and those this
/// account may not see are left out.
#[derive(Debug, Default)]
pub struct ThreadPage {
    pub threads: Vec<ready::Channel>,
    /// Discord has more after these.
    pub more: bool,
    /// In a forum, each post's first message, by post, as its card shows
    /// it; none where it was deleted.
    pub starters: Starters,
}

/// Forum posts' first messages, by post id; none for one deleted.
pub type Starters = Vec<(String, Option<forum::Starter>)>;
/// How many minutes of quiet archive a thread, unless its channel says.
pub(super) const DEFAULT_ARCHIVE: u16 = 4320;
/// Discord's answer to a search of a DM it hasn't indexed yet.
const INDEX_NOT_READY: u64 = 110000;

/// What a channel's dialog edits; see [`Discord::channel_settings`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelSettings {
    pub name: String,
    pub topic: String,
    pub slowmode: u32,
    pub nsfw: bool,
    /// Its `type`: 0 for text, 5 for announcement, 2 for voice and so on.
    pub kind: u8,
    /// A voice channel's: how many people it takes, 0 for no limit; its
    /// bitrate in bits per second; its `rtc_region`, none for Automatic;
    /// and its `video_quality_mode`, 1 for Auto or 2 for 720p.
    pub user_limit: u32,
    pub bitrate: u32,
    pub region: Option<String>,
    pub video_quality: u8,
    /// `default_auto_archive_duration`, in minutes; 0 without one.
    pub archive_after: u32,
    /// Its `flags`, sent whole when one changes.
    pub flags: u64,
    /// What a forum chooses for its posts; none for another channel.
    pub forum: Option<crate::forum::Defaults>,
}

/// A voice region a voice channel's Region Override may name, from
/// `GET /guilds/{id}/regions`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceRegion {
    pub id: String,
    pub name: String,
}

impl ChannelSettings {
    fn of(channel: &Value) -> Self {
        Self {
            name: channel["name"].as_str().unwrap_or_default().to_owned(),
            topic: channel["topic"].as_str().unwrap_or_default().to_owned(),
            slowmode: channel["rate_limit_per_user"]
                .as_u64()
                .and_then(|seconds| u32::try_from(seconds).ok())
                .unwrap_or_default(),
            nsfw: channel["nsfw"].as_bool().unwrap_or(false),
            kind: channel["type"]
                .as_u64()
                .and_then(|kind| u8::try_from(kind).ok())
                .unwrap_or_default(),
            user_limit: channel["user_limit"]
                .as_u64()
                .and_then(|limit| u32::try_from(limit).ok())
                .unwrap_or_default(),
            bitrate: channel["bitrate"]
                .as_u64()
                .and_then(|bitrate| u32::try_from(bitrate).ok())
                .unwrap_or_default(),
            region: channel["rtc_region"].as_str().map(str::to_owned),
            // Discord leaves it out, or null, for Auto.
            video_quality: channel["video_quality_mode"]
                .as_u64()
                .and_then(|mode| u8::try_from(mode).ok())
                .unwrap_or(1),
            archive_after: channel["default_auto_archive_duration"]
                .as_u64()
                .and_then(|minutes| u32::try_from(minutes).ok())
                .unwrap_or_default(),
            flags: channel["flags"].as_u64().unwrap_or_default(),
            forum: crate::forum::Defaults::of(channel),
        }
    }

    /// The body of `PATCH /channels/{id}` that changes `was` into this,
    /// as Discord's client sends it: only the fields that changed.
    fn changes(&self, was: &Self) -> Value {
        let mut body = json!({});
        if self.name != was.name {
            body["name"] = json!(self.name);
        }
        if self.topic != was.topic {
            body["topic"] = json!(self.topic);
        }
        if self.slowmode != was.slowmode {
            body["rate_limit_per_user"] = json!(self.slowmode);
        }
        if self.nsfw != was.nsfw {
            body["nsfw"] = json!(self.nsfw);
        }
        if self.kind != was.kind {
            body["type"] = json!(self.kind);
        }
        if self.user_limit != was.user_limit {
            body["user_limit"] = json!(self.user_limit);
        }
        if self.bitrate != was.bitrate {
            body["bitrate"] = json!(self.bitrate);
        }
        if self.region != was.region {
            body["rtc_region"] = json!(self.region);
        }
        if self.video_quality != was.video_quality {
            body["video_quality_mode"] = json!(self.video_quality);
        }
        // None of its own stays none until one is chosen.
        if self.archive_after != was.archive_after && self.archive_after != 0 {
            body["default_auto_archive_duration"] = json!(self.archive_after);
        }
        if self.flags != was.flags {
            body["flags"] = json!(self.flags);
        }
        if let (Some(forum), Some(was)) = (&self.forum, &was.forum) {
            forum.changes(was, &mut body);
        }
        body
    }
}

/// A handle to the connection. It ends when every handle is dropped.
/// Where the Activity panel's feed last left off.
#[derive(Default)]
pub(super) struct FeedPlace {
    /// What the next request sends.
    pub(super) token: Option<String>,
    /// How long after Discord says it's stale to ask again.
    pub(super) stale_after_ms: Option<u64>,
}

impl Discord {
    /// A channel's name, topic, slowmode in seconds and whether it's
    /// age-restricted, as its dialog edits them.
    pub async fn channel_settings(&self, channel: &str) -> Result<ChannelSettings> {
        let channel = self.api.channel(channel).await?;
        Ok(ChannelSettings::of(&channel))
    }

    /// Makes a channel of `kind`, `0` for text, `2` for voice, `4` for a
    /// category, `5` for announcement, `13` for a stage or `15` for a
    /// forum, in a server, in the category `parent` and with
    /// `overwrites`, or copying the permissions, topic, slowmode, age
    /// restriction, voice settings and a forum's tags, default reaction,
    /// sort order and layout of `copy_of`, as Discord's Duplicate Channel
    /// does; its id. Snapshots show it once its CHANNEL_CREATE comes.
    pub async fn create_channel(
        &self,
        guild: &str,
        kind: u8,
        parent: Option<&str>,
        copy_of: Option<&str>,
        settings: &ChannelSettings,
        overwrites: &[ready::Overwrite],
    ) -> Result<String> {
        let overwrites: Vec<Value> = overwrites.iter().map(overwrite_body).collect();
        let mut body =
            json!({"name": settings.name, "type": kind, "permission_overwrites": overwrites});
        if let Some(source) = copy_of {
            let source = self.api.channel(source).await?;
            for key in [
                "type",
                "permission_overwrites",
                "parent_id",
                "topic",
                "nsfw",
                "rate_limit_per_user",
                "default_auto_archive_duration",
                "bitrate",
                "user_limit",
                "rtc_region",
                "available_tags",
                "default_reaction_emoji",
                "default_sort_order",
                "default_forum_layout",
                "default_tag_setting",
                "default_thread_rate_limit_per_user",
            ] {
                if !source[key].is_null() {
                    body[key] = source[key].clone();
                }
            }
            // The tags' ids are the source's: the copy's are new ones.
            let tags = body.get_mut("available_tags").and_then(Value::as_array_mut);
            for tag in tags.into_iter().flatten() {
                if let Some(tag) = tag.as_object_mut() {
                    tag.remove("id");
                }
            }
        } else if kind == 0 {
            body["topic"] = json!(Some(settings.topic.as_str()).filter(|topic| !topic.is_empty()));
            body["rate_limit_per_user"] = json!(settings.slowmode);
            body["nsfw"] = json!(settings.nsfw);
            if settings.archive_after != 0 {
                body["default_auto_archive_duration"] = json!(settings.archive_after);
            }
        }
        if let Some(parent) = parent.filter(|_| copy_of.is_none()) {
            body["parent_id"] = json!(parent);
        }
        let made = self.api.create_channel(guild, &body).await?;
        made["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("Discord made no channel."))
    }

    /// Changes a channel's or category's settings from `was` to
    /// `settings`, sending only what changed, as Discord's client does:
    /// its name, a text channel's topic, slowmode, age restriction, Hide
    /// After Inactivity and type (0 text, 5 announcement), a voice
    /// channel's user limit, bitrate, region and video quality.
    pub async fn edit_channel(
        &self,
        channel: &str,
        was: &ChannelSettings,
        settings: &ChannelSettings,
    ) -> Result<()> {
        self.api.edit_channel(channel, &settings.changes(was)).await
    }

    /// The voice regions a server's voice channels may be set to, as
    /// Region Override lists them, leaving out deprecated ones as Discord's
    /// client does.
    pub async fn voice_regions(&self, guild: &str) -> Result<Vec<VoiceRegion>> {
        let regions = self.api.guild_regions(guild).await?;
        Ok(regions
            .as_array()
            .into_iter()
            .flatten()
            .filter(|region| !region["deprecated"].as_bool().unwrap_or(false))
            .filter_map(|region| {
                Some(VoiceRegion {
                    id: region["id"].as_str()?.to_owned(),
                    name: region["name"].as_str()?.to_owned(),
                })
            })
            .collect())
    }

    /// Gives a forum these tags, in this order: those left out are deleted,
    /// and new ones get ids; see [`crate::forum::tags_body`]. Snapshots show
    /// them once Discord's CHANNEL_UPDATE comes.
    pub async fn edit_forum_tags(&self, forum: &str, tags: &[crate::forum::TagEdit]) -> Result<()> {
        self.api
            .edit_channel(forum, &crate::forum::tags_body(tags))
            .await
    }

    /// Moves a server's channels and categories, as dragging them in the
    /// channel list does, locking the permissions of the channel `lock`
    /// names to its new category's. The list shows them moved at once,
    /// and as they were again if Discord refuses.
    pub async fn move_channels(
        &self,
        guild: &str,
        placements: Vec<ready::Placement>,
        lock: Option<&str>,
    ) -> Result<()> {
        let body: Vec<Value> = placements
            .iter()
            .map(|placement| {
                let mut entry = json!({"id": placement.id, "position": placement.position});
                if let Some(parent) = &placement.parent {
                    entry["parent_id"] = json!(parent);
                }
                if lock == Some(placement.id.as_str()) {
                    entry["lock_permissions"] = json!(true);
                }
                entry
            })
            .collect();
        let (reply, was) = oneshot::channel();
        let _ = self.requests.send(Request::Place {
            guild: guild.into(),
            placements,
            reply: Some(reply),
        });
        let result = self.api.move_channels(guild, &Value::Array(body)).await;
        if result.is_err()
            && let Ok(placements) = was.await
        {
            let _ = self.requests.send(Request::Place {
                guild: guild.into(),
                placements,
                reply: None,
            });
        }
        result
    }

    /// The channels of a server whose newest message is known, by id, each
    /// with that message's snowflake: what READY said and the gateway brought
    /// since, so Discord isn't asked. The message may be gone by now.
    pub async fn newest_messages(&self, guild: &str) -> Result<Vec<(String, u64)>> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::NewestMessages {
                guild: guild.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .context("Discord isn't connected yet. Try again in a moment.")
    }

    /// Deletes a server's channel or category for good.
    pub async fn delete_channel(&self, channel: &str) -> Result<()> {
        self.api.delete_channel(channel).await
    }

    /// Renames a group DM, an empty name going back to its members',
    /// and gives it `icon`, a picture as a data address, when there is one.
    pub async fn edit_group(
        &self,
        channel: &str,
        name: Option<&str>,
        icon: Option<Value>,
    ) -> Result<()> {
        let mut body = json!({});
        // An empty name takes the group's away; none leaves it.
        if let Some(name) = name {
            body["name"] = json!((!name.is_empty()).then_some(name));
        }
        if let Some(icon) = icon {
            body["icon"] = icon;
        }
        self.api.edit_channel(channel, &body).await
    }

    /// Sets a voice channel's status; none clears it.
    pub async fn set_voice_status(&self, channel: &str, status: Option<&str>) -> Result<()> {
        self.api.set_voice_status(channel, status).await
    }

    /// Sets these overwrites on a channel or category, one request each,
    /// one after another, as Channel Permissions saves them; the first
    /// Discord refuses stops the rest.
    pub async fn put_overwrites(
        &self,
        channel: &str,
        overwrites: &[ready::Overwrite],
    ) -> Result<()> {
        for overwrite in overwrites {
            self.api
                .put_overwrite(channel, &overwrite.id, &overwrite_body(overwrite))
                .await?;
        }
        Ok(())
    }

    /// Takes a role's or member's overwrite off a channel or category.
    pub async fn delete_overwrite(&self, channel: &str, id: &str) -> Result<()> {
        self.api.delete_overwrite(channel, id).await
    }

    /// Gives a channel exactly these overwrites, its category's, as Sync
    /// Now does.
    pub async fn sync_overwrites(
        &self,
        channel: &str,
        overwrites: &[ready::Overwrite],
    ) -> Result<()> {
        let overwrites: Vec<Value> = overwrites.iter().map(overwrite_body).collect();
        self.api
            .edit_channel(channel, &json!({"permission_overwrites": overwrites}))
            .await
    }

    /// A channel's own overwrites as Discord last said; none for one it
    /// doesn't list.
    pub fn channel_rights(&self, guild: &str, channel: &str) -> Option<Vec<ready::Overwrite>> {
        let snapshot = self.snapshots.borrow();
        let server = snapshot.servers.iter().find(|server| server.id == guild)?;
        let overwrites = match server.server.channel(channel) {
            Some(known) => &known.overwrites,
            None => &server.server.categories.get(channel)?.overwrites,
        };
        Some(overwrites.to_vec())
    }

    /// Whether this account would still see a channel, and could change its
    /// permissions, with these overwrites, as Discord sees it.
    pub fn keeps_channel(&self, guild: &str, overwrites: &[ready::Overwrite]) -> bool {
        let snapshot = self.snapshots.borrow();
        let needed = ready::permission::VIEW_CHANNEL | ready::permission::MANAGE_ROLES;
        let server = snapshot.servers.iter().find(|server| server.id == guild);
        match (server, snapshot.user_id.as_deref()) {
            (Some(server), Some(me)) => {
                let roles = &server.marks.roles;
                server.really_overwritten(overwrites, me, roles) & needed == needed
            }
            _ => false,
        }
    }

    /// Learns of a thread of a server, by id, to open in place of the
    /// channel on screen, or `beside` it: snapshots list it while it's on
    /// screen, as Discord tells a user account only of the threads it
    /// joined. One the server's snapshot or an open list of threads has
    /// opens from that; BACKCORD asks Discord for the rest.
    /// `listed` is what [`Self::listed_thread`] gave for it.
    pub async fn open_thread(
        &self,
        guild: &str,
        thread: &str,
        listed: Option<Value>,
        beside: bool,
    ) -> Result<()> {
        let known = self
            .snapshots
            .borrow()
            .servers
            .iter()
            .find(|server| server.id == guild)
            .is_some_and(|server| server.threads.iter().any(|known| known.id == thread));
        let value = match (known, listed) {
            (true, _) => None,
            (false, Some(value)) => Some(value),
            (false, None) => Some(self.api.channel(thread).await?),
        };
        if let Some(value) = &value
            && (!ready::is_thread(value) || value["guild_id"] != guild)
        {
            bail!("That isn't a thread of this server.");
        }
        let _ = self.requests.send(Request::OpenThread {
            guild: guild.into(),
            id: thread.into(),
            thread: value,
            beside,
        });
        Ok(())
    }

    /// A page of a server channel's threads, as its list of threads shows
    /// them: the archived ones, [`api::THREAD_PAGE`] from the `offset`th,
    /// those with the newest messages first; or with a `name`, the active
    /// and archived ones Discord finds by it. Their owners' names are
    /// learnt, waiting a while for them. Discord indexes a channel the
    /// first time it's searched, and asks to be asked again until it has.
    pub async fn threads(
        &self,
        guild: &str,
        channel: &str,
        name: Option<&str>,
        offset: u32,
    ) -> Result<ThreadPage> {
        let mut waited = Duration::ZERO;
        loop {
            let answer = self.api.search_threads(channel, name, offset).await?;
            if let Some(found) = answer["threads"].as_array() {
                return Ok(self.thread_page(guild, &answer, found).await);
            }
            if answer["code"].as_u64() != Some(INDEX_NOT_READY) {
                bail!("could not understand Discord's answer");
            }
            let Some(wait) = index_wait(&answer, &mut waited) else {
                break;
            };
            tokio::time::sleep(wait).await;
        }
        Err(anyhow!(
            "Discord is still getting these threads ready to search. Try again in a moment."
        ))
    }

    async fn thread_page(&self, guild: &str, answer: &Value, found: &[Value]) -> ThreadPage {
        let threads = self.listed_page(guild, answer, found);
        // A forum's posts come with their first messages.
        let forum = {
            let snapshot = self.snapshots.borrow();
            let parent = threads.first().and_then(|thread| thread.parent.as_deref());
            snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .and_then(|server| server.channel(parent?))
                .is_some_and(|parent| parent.forum.is_some())
        };
        let starters = match forum {
            true => {
                let first = answer["first_messages"].as_array();
                let posts = threads.iter().map(|thread| {
                    let message = first
                        .into_iter()
                        .flatten()
                        .find(|message| message["channel_id"].as_str() == Some(thread.id.as_str()));
                    (thread.id.as_str(), message)
                });
                self.starters(guild, posts)
            }
            false => vec![],
        };
        let people = threads
            .iter()
            .filter_map(|thread| thread.thread.as_ref()?.owner.as_deref())
            .chain(
                starters
                    .iter()
                    .filter_map(|(_, starter)| Some(starter.as_ref()?.author.as_str())),
            );
        self.ask_members(guild, people).await;
        ThreadPage {
            threads,
            more: answer["has_more"].as_bool().unwrap_or(false),
            starters,
        }
    }

    /// The first messages of a forum's posts, by id, at most
    /// [`api::POSTS_PER_ASK`] of them, as their cards show them; the names
    /// of those who wrote them come first, if they come soon.
    pub async fn posts(&self, guild: &str, forum: &str, posts: &[&str]) -> Result<Starters> {
        let posts = &posts[..posts.len().min(api::POSTS_PER_ASK)];
        let answer = self.api.post_data(forum, posts).await?;
        let Some(found) = answer["threads"].as_object() else {
            bail!("could not understand Discord's answer");
        };
        {
            let mut names = self.write_names();
            for data in found.values() {
                if data["owner"].is_object() {
                    names.learn_member(guild, &data["owner"]);
                }
            }
        }
        let starters = self.starters(
            guild,
            posts.iter().map(|post| {
                // One deleted meanwhile isn't in the answer.
                let message = found
                    .get(*post)
                    .map(|data| &data["first_message"])
                    .filter(|first| first.is_object());
                (*post, message)
            }),
        );
        let authors = starters
            .iter()
            .filter_map(|(_, starter)| Some(starter.as_ref()?.author.as_str()));
        self.ask_members(guild, authors).await;
        Ok(starters)
    }

    /// Posts' first messages as their cards show them, learning their
    /// authors' names.
    fn starters<'a>(
        &self,
        guild: &str,
        posts: impl Iterator<Item = (&'a str, Option<&'a Value>)>,
    ) -> Starters {
        let mut names = self.write_names();
        posts
            .map(|(post, message)| {
                let starter = message.and_then(|message| {
                    names.learn_message(Some(guild), message);
                    forum::Starter::of(message)
                });
                (post.to_owned(), starter)
            })
            .collect()
    }

    /// Starts a thread in a server's text or announcement channel, from
    /// one of its messages or from none, as Discord's client does: a
    /// private one, an announcement thread in an announcement channel, else
    /// a public one, archiving after the channel's default quiet, or three
    /// days. `location` is where in the client it started, such as
    /// "Message". Returns the thread's id; it lists once Discord's
    /// THREAD_CREATE and THREAD_MEMBERS_UPDATE come.
    pub async fn start_thread(
        &self,
        guild: &str,
        channel: &str,
        message: Option<&str>,
        name: &str,
        private: bool,
        location: &str,
    ) -> Result<String> {
        let (announcement, archive_after) = {
            let snapshot = self.snapshots.borrow();
            let parent = snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .and_then(|server| server.channel(channel))
                .ok_or_else(|| anyhow!("BACKCORD doesn't know that channel."))?;
            (parent.announcement, parent.archive_after)
        };
        let kind = match (private, announcement) {
            (true, false) => ready::PRIVATE_THREAD,
            (true, true) => bail!("An announcement channel has no private threads."),
            (false, true) => ready::ANNOUNCEMENT_THREAD,
            (false, false) => ready::PUBLIC_THREAD,
        };
        let body = json!({
            "name": name,
            "type": kind,
            "auto_archive_duration": match archive_after {
                0 => DEFAULT_ARCHIVE,
                minutes => minutes,
            },
            "location": location,
        });
        let thread = self.api.create_thread(channel, message, &body).await?;
        thread["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// A thread an open list of threads found, by id, as Discord gave it,
    /// to open with [`Self::open_thread`]; ask before the list closes.
    pub fn listed_thread(&self, thread: &str) -> Option<Value> {
        self.lock_listed().get(thread).cloned()
    }

    /// Forgets the threads a list of threads found, as it closes.
    pub fn forget_listed_threads(&self) {
        let mut listed = self.lock_listed();
        listed.clear();
        listed.shrink_to_fit();
    }

    pub(super) fn lock_listed(&self) -> std::sync::MutexGuard<'_, HashMap<String, Value>> {
        self.listed_threads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Shows a thread of a server beside the channel on screen, or with
    /// none, stops; snapshots list it meanwhile.
    pub fn beside(&self, guild: &str, thread: Option<&str>) {
        let _ = self.requests.send(Request::Beside {
            guild: guild.into(),
            thread: thread.map(str::to_owned),
        });
    }

    /// Joins a thread, or leaves it with `join` false; `location` is the
    /// menu it was chosen from, as Discord's client names it, such as
    /// "Context Menu". Snapshots show it once Discord's
    /// THREAD_MEMBERS_UPDATE comes; one left stays open, as in Discord's
    /// client.
    pub async fn join_thread(&self, thread: &str, join: bool, location: &str) -> Result<()> {
        self.api.thread_member(thread, join, location).await
    }

    /// Opens a closed thread that isn't locked, then joins it: Discord
    /// refuses anyone joining an archived one ("Thread is archived").
    pub async fn join_closed_thread(&self, thread: &str, location: &str) -> Result<()> {
        self.set_thread_state(thread, Some(false), None).await?;
        self.join_thread(thread, true, location).await
    }

    /// Closes a thread or forum post, or opens it again, with `archived`;
    /// locks or unlocks it with `locked`; as Discord's client does from its
    /// menu: `PATCH /channels/{id}` with those fields alone. Snapshots show
    /// it once Discord's THREAD_UPDATE comes.
    pub async fn set_thread_state(
        &self,
        thread: &str,
        archived: Option<bool>,
        locked: Option<bool>,
    ) -> Result<()> {
        let mut body = serde_json::Map::new();
        if let Some(archived) = archived {
            body.insert("archived".into(), archived.into());
        }
        if let Some(locked) = locked {
            body.insert("locked".into(), locked.into());
        }
        self.api.edit_channel(thread, &Value::Object(body)).await
    }

    /// Changes this account's notifications in a thread it's in: its mute,
    /// or which of its messages notify. Snapshots show it once Discord's
    /// THREAD_MEMBER_UPDATE comes.
    pub async fn change_thread_notifications(&self, thread: &str, change: Change) -> Result<()> {
        let body = change
            .thread_body()
            .ok_or_else(|| anyhow!("A thread has no such setting."))?;
        self.api.thread_settings(thread, &body).await
    }
}
