//! A server's channels and threads.

use super::*;

impl Api {
    /// Discord's answer to a search of a channel's threads, as its client's
    /// list of threads asks: the archived ones, the newest message first,
    /// [`THREAD_PAGE`] from the `offset`th; or with a `name`, those of
    /// either kind it matches.
    pub async fn search_threads(
        &self,
        channel: &str,
        name: Option<&str>,
        offset: u32,
    ) -> Result<Value> {
        let path = match name {
            Some(name) => {
                let mut path = format!(
                    "/channels/{channel}/threads/search?name={}&tag_setting=match_some",
                    encode(name)
                );
                // The first page as Discord's client asks for it.
                if offset > 0 {
                    let _ = write!(path, "&limit={THREAD_PAGE}&offset={offset}");
                }
                path
            }
            None => format!(
                "/channels/{channel}/threads/search?archived=true&sort_by=last_message_time\
                 &sort_order=desc&limit={THREAD_PAGE}&tag_setting=match_some&offset={offset}"
            ),
        };
        self.json(self.request(Method::GET, &path)).await
    }

    /// Starts a thread in `channel`, from its `message` or from none, with
    /// `body` as Discord's client sends it; the thread's channel object.
    /// Discord sends THREAD_CREATE, and adds this account to it.
    pub async fn create_thread(
        &self,
        channel: &str,
        message: Option<&str>,
        body: &Value,
    ) -> Result<Value> {
        let path = match message {
            Some(message) => format!("/channels/{channel}/messages/{message}/threads"),
            None => format!("/channels/{channel}/threads"),
        };
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Posts in a forum, as Discord's client does: a thread named `title`,
    /// archiving after `archive_after` minutes of quiet, with the forum's
    /// tags by id and a first message of `content` and uploaded files. The
    /// post's channel object; Discord sends THREAD_CREATE and the message.
    pub async fn create_post(
        &self,
        forum: &str,
        title: &str,
        archive_after: u16,
        tags: &[String],
        content: &str,
        uploads: &[Upload],
    ) -> Result<Value> {
        let path = format!("/channels/{forum}/threads?use_nested_fields=true");
        self.json(with_json(
            self.request(Method::POST, &path),
            &post_body(title, archive_after, tags, content, uploads),
        ))
        .await
    }

    /// The first and newest messages of a forum's posts, and who started
    /// them, by post: `{"threads": {id: {"first_message", ...}}}`. Discord's
    /// client asks for at most [`POSTS_PER_ASK`] at a time.
    pub async fn post_data(&self, forum: &str, posts: &[&str]) -> Result<Value> {
        let path = format!("/channels/{forum}/post-data");
        let body = serde_json::json!({ "thread_ids": posts });
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Joins a thread, or leaves it with `join` false, as Discord's client
    /// does: a POST to join, though the docs say PUT, and `location` saying
    /// where in the client, such as "Context Menu". Discord answers with
    /// THREAD_MEMBERS_UPDATE.
    pub async fn thread_member(&self, thread: &str, join: bool, location: &str) -> Result<()> {
        let path = format!(
            "/channels/{thread}/thread-members/@me?location={}",
            encode(location)
        );
        let method = if join { Method::POST } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Changes this account's settings in a thread it's in, as `body` says:
    /// its mute or its notification flags. Discord answers with the thread
    /// member, or 204 when nothing changed, and sends THREAD_MEMBER_UPDATE.
    pub async fn thread_settings(&self, thread: &str, body: &Value) -> Result<()> {
        let path = format!("/channels/{thread}/thread-members/@me/settings");
        self.empty(with_json(self.request(Method::PATCH, &path), body))
            .await
    }

    /// A channel object, as `GET /channels/{id}` gives it.
    pub async fn channel(&self, channel: &str) -> Result<Value> {
        let path = format!("/channels/{channel}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// A server's channels and categories, as channel objects.
    pub async fn guild_channels(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/channels");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Makes a channel or category in a server from `body`, a channel
    /// object's fields; the new channel object. Discord sends CHANNEL_CREATE.
    pub async fn create_channel(&self, guild: &str, body: &Value) -> Result<Value> {
        let path = format!("/guilds/{guild}/channels");
        let body = &*crate::localedit::real_out(crate::localedit::Kind::Channel, None, body);
        self.json(with_json(self.request(Method::POST, &path), body))
            .await
    }

    /// Changes a channel's or category's fields that `body` names; Discord
    /// sends CHANNEL_UPDATE.
    pub async fn edit_channel(&self, channel: &str, body: &Value) -> Result<()> {
        let path = format!("/channels/{channel}");
        let body =
            &*crate::localedit::real_out(crate::localedit::Kind::Channel, Some(channel), body);
        self.json(with_json(self.request(Method::PATCH, &path), body))
            .await
            .map(drop)
    }

    /// The voice regions a server's voice channels may be set to:
    /// `[{"id", "name", "optimal", "deprecated", "custom"}, ...]`.
    pub async fn guild_regions(&self, guild: &str) -> Result<Value> {
        let path = format!("/guilds/{guild}/regions");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Moves a server's channels and categories, `[{"id", "position",
    /// "parent_id", "lock_permissions"}, ...]`, the last two optional;
    /// Discord sends CHANNEL_UPDATE for each that changed.
    pub async fn move_channels(&self, guild: &str, moves: &Value) -> Result<()> {
        let path = format!("/guilds/{guild}/channels");
        self.empty(with_json(self.request(Method::PATCH, &path), moves))
            .await
    }

    /// Deletes a server's channel or category for good; Discord sends
    /// CHANNEL_DELETE, and moves a category's channels out of it.
    pub async fn delete_channel(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}");
        self.json(self.request(Method::DELETE, &path))
            .await
            .map(drop)
    }

    /// Sets a voice channel's status, the line under its name; none clears
    /// it. Discord sends VOICE_CHANNEL_STATUS_UPDATE.
    pub async fn set_voice_status(&self, channel: &str, status: Option<&str>) -> Result<()> {
        let path = format!("/channels/{channel}/voice-status");
        self.empty(with_json(
            self.request(Method::PUT, &path),
            &json!({"status": status}),
        ))
        .await
    }

    /// Sets a role's or member's overwrite in a channel or category, as
    /// Channel Permissions saves each one; Discord sends CHANNEL_UPDATE.
    pub async fn put_overwrite(&self, channel: &str, id: &str, body: &Value) -> Result<()> {
        let path = format!("/channels/{channel}/permissions/{id}");
        self.empty(with_json(self.request(Method::PUT, &path), body))
            .await
    }

    /// Takes a role's or member's overwrite off a channel or category;
    /// Discord sends CHANNEL_UPDATE.
    pub async fn delete_overwrite(&self, channel: &str, id: &str) -> Result<()> {
        let path = format!("/channels/{channel}/permissions/{id}");
        self.empty(self.request(Method::DELETE, &path)).await
    }
}
