//! Reading, sending and changing messages, and searching them.

use super::*;

/// How a message goes, besides what it says.
#[derive(Clone, Copy, Debug)]
pub struct Sending<'a> {
    /// Matches the message to its echo from the gateway.
    pub nonce: &'a str,
    /// The message it replies to, in the same channel.
    pub reply: Option<&'a str>,
    /// Whether a reply notifies the author of what it replies to.
    pub ping_reply: bool,
    /// Notifies nobody, as `@silent` does.
    pub silent: bool,
    /// Read aloud to those viewing the channel, as `/tts` sends it;
    /// Discord leaves it out without Send TTS Messages.
    pub tts: bool,
    /// Counts its files as they go.
    pub progress: Option<&'a std::sync::Arc<crate::upload_progress::Progress>>,
}

/// A poll to post, as Discord's "Create a Poll" dialog makes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewPoll {
    pub question: String,
    pub answers: Vec<NewAnswer>,
    /// How long it takes votes, in hours: up to 32 days'.
    pub hours: u32,
    pub multiselect: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewAnswer {
    pub text: String,
    /// The emoji itself, or a custom one's `name:id`, as a reaction takes it.
    pub emoji: Option<String>,
}

impl NewPoll {
    /// The poll as a message's `poll` field takes it. A custom emoji goes
    /// by its id alone, as Discord's client sends it.
    pub(super) fn body(&self) -> Value {
        let answers: Vec<Value> = self
            .answers
            .iter()
            .map(|answer| {
                let mut media = json!({"text": answer.text});
                match answer.emoji.as_deref().map(|emoji| emoji.split_once(':')) {
                    Some(Some((_, id))) => media["emoji"] = json!({"id": id, "name": ""}),
                    Some(None) => media["emoji"] = json!({"name": answer.emoji}),
                    None => {}
                }
                json!({"poll_media": media})
            })
            .collect();
        json!({
            "question": {"text": self.question},
            "answers": answers,
            "allow_multiselect": self.multiselect,
            "duration": self.hours,
            "layout_type": 1,
        })
    }
}

/// The message flag of `@silent`: no push or desktop notifications.
pub(crate) const SUPPRESS_NOTIFICATIONS: u64 = 1 << 12;
const IS_VOICE_MESSAGE: u64 = 1 << 13;
/// The type of a message reference that forwards the message, rather than
/// replying to it.
const FORWARD: u64 = 1;

/// What a search of messages gave: Discord's page, or its answer that it's
/// still indexing, with the whole seconds its `Retry-After` asks to wait.
#[derive(Debug)]
pub enum Searched {
    Page(Value),
    Indexing(Option<u64>),
}

/// Which of a channel's messages a page holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span<'a> {
    /// The newest.
    Latest,
    /// Those before a snowflake.
    Before(&'a str),
    /// Those after a snowflake, which Discord's client asks for as the
    /// timeline scrolls down through older messages.
    After(&'a str),
    /// Those on both sides of a snowflake, as for a jump to a message;
    /// Discord answers even when no message has it.
    Around(&'a str),
}

/// A voice message's recording, as its attachment says to Discord: how
/// long it plays, in seconds, and its loudness, base64 of up to 256 bytes,
/// each from 0 to 255, as Discord's apps send it.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceClip {
    pub duration_secs: f32,
    pub waveform: String,
}

impl Api {
    /// The latest messages that mention this account, newest first, as
    /// Discord's inbox lists them: with its roles' mentions and
    /// `@everyone` and `@here` as `roles` and `everyone` say, and only
    /// those of `guild` when one is given.
    pub async fn recent_mentions(
        &self,
        everyone: bool,
        roles: bool,
        guild: Option<&str>,
    ) -> Result<Vec<Value>> {
        let mut path = format!("/users/@me/mentions?limit=25&roles={roles}&everyone={everyone}");
        if let Some(guild) = guild {
            let _ = write!(path, "&guild_id={}", encode(guild));
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages),
            other => Err(not_a_list("/users/@me/mentions", None, Some(&other))),
        }
    }

    /// Takes a message off this account's recent mentions, as the inbox's
    /// Mentions does when it's marked read.
    pub async fn delete_recent_mention(&self, message: &str) -> Result<()> {
        let path = format!("/users/@me/mentions/{}", encode(message));
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// The newest items of Discord's notification center, its inbox's For
    /// You: friend requests and suggestions, streams, events, reactions
    /// and the like. Mentions are left to [`Self::recent_mentions`].
    pub async fn notification_items(&self) -> Result<Vec<Value>> {
        let path = "/users/@me/notification-center/items?limit=50&with_mentions=false";
        let mut answer = self.json(self.request(Method::GET, path)).await?;
        match answer.get_mut("items").map(Value::take) {
            Some(Value::Array(items)) => Ok(items),
            other => Err(not_a_list(
                "/users/@me/notification-center/items",
                Some("items"),
                other.as_ref(),
            )),
        }
    }

    /// Marks an item of the notification center read, on every device.
    pub async fn read_notification_item(&self, item: &str) -> Result<()> {
        let path = format!("/users/@me/notification-center/items/{}/ack", encode(item));
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Takes an item, other than a mention, out of the notification center.
    pub async fn delete_notification_item(&self, item: &str) -> Result<()> {
        let path = format!("/users/@me/notification-center/items/{}", encode(item));
        self.empty(with_json(
            self.request(Method::DELETE, &path),
            &json!({ "item_type": "regular" }),
        ))
        .await
    }

    /// Up to [`page`] messages of a channel, newest first, as [`Span`] says.
    pub async fn messages(&self, channel: &str, span: Span<'_>) -> Result<Vec<Value>> {
        let mut path = format!("/channels/{channel}/messages?limit={}", page());
        let from = match span {
            Span::Latest => None,
            Span::Before(id) => Some(("before", id)),
            Span::After(id) => Some(("after", id)),
            Span::Around(id) => Some(("around", id)),
        };
        if let Some((side, id)) = from {
            let _ = write!(path, "&{side}={id}");
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages),
            other => Err(not_a_list("/channels/:x/messages", None, Some(&other))),
        }
    }

    /// Up to `limit` messages of a channel, at most [`EXPORT_PAGE`],
    /// newest first: those before a snowflake, or the newest. Export Chat
    /// asks for them a page at a time.
    pub async fn messages_before(
        &self,
        channel: &str,
        before: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Value>> {
        let limit = limit.clamp(1, EXPORT_PAGE);
        let mut path = format!("/channels/{channel}/messages?limit={limit}");
        if let Some(before) = before {
            let _ = write!(path, "&before={}", encode(before));
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages),
            other => Err(not_a_list("/channels/:x/messages", None, Some(&other))),
        }
    }

    /// A message of a channel, or none once it's gone. User accounts can't
    /// ask for one message by its id, so this asks as Discord's client does,
    /// for the one around it, which is another message when it's gone.
    pub async fn message(&self, channel: &str, id: &str) -> Result<Option<Value>> {
        let path = format!("/channels/{channel}/messages?limit=1&around={id}");
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(messages) => Ok(messages
                .into_iter()
                .find(|message| message["id"].as_str() == Some(id))),
            other => Err(not_a_list("/channels/:x/messages", None, Some(&other))),
        }
    }

    /// Sends a message, as a reply when `options` names one in the same
    /// channel, with uploaded files.
    pub async fn send(
        &self,
        guild: Option<&str>,
        channel: &str,
        content: &str,
        options: Sending<'_>,
        uploads: &[Upload],
    ) -> Result<Value> {
        let mut body = message_body(content, options.nonce);
        body["tts"] = options.tts.into();
        let mut flags = 0;
        if options.silent {
            flags |= SUPPRESS_NOTIFICATIONS;
        }
        // A voice message is its recording alone, flagged.
        if uploads.iter().any(|upload| upload.voice.is_some()) {
            flags |= IS_VOICE_MESSAGE;
        }
        if flags != 0 {
            body["flags"] = flags.into();
        }
        if !uploads.is_empty() {
            body["attachments"] = attachments(uploads);
        }
        if let Some(reply) = options.reply {
            body["message_reference"] = json!({
                "guild_id": guild,
                "channel_id": channel,
                "message_id": reply,
                "type": 0,
                // The message replied to may be deleted meanwhile: the
                // reply then goes as a plain message rather than failing
                // with "Unknown message".
                "fail_if_not_exists": false,
            });
            // As Discord's client asks for a reply with its mention off:
            // everyone the text mentions, but not the author replied to.
            if !options.ping_reply {
                body["allowed_mentions"] = json!({
                    "parse": ["users", "roles", "everyone"],
                    "replied_user": false,
                });
            }
        }
        let path = format!("/channels/{channel}/messages");
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Posts a poll, a message with nothing else.
    pub async fn send_poll(&self, channel: &str, poll: &NewPoll, nonce: &str) -> Result<Value> {
        let mut body = message_body("", nonce);
        body["poll"] = poll.body();
        let path = format!("/channels/{channel}/messages");
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Posts a sticker, a message with nothing else, as Discord's client
    /// does when a sticker is clicked in its picker.
    pub async fn send_sticker(&self, channel: &str, sticker: &str, nonce: &str) -> Result<Value> {
        let mut body = message_body("", nonce);
        body["sticker_ids"] = json!([sticker]);
        let path = format!("/channels/{channel}/messages");
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Sends a message of text alone from somewhere other than the
    /// composer, saying where as Discord's client does: `context_menu` for
    /// the link Invite to Server sends, `forwarding` for the message added
    /// to a forward.
    pub async fn send_from(
        &self,
        place: &str,
        channel: &str,
        content: &str,
        nonce: &str,
        silent: bool,
    ) -> Result<Value> {
        let mut body = message_body(content, nonce);
        if silent {
            body["flags"] = SUPPRESS_NOTIFICATIONS.into();
        }
        let path = format!("/channels/{channel}/messages");
        let request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", context(place));
        self.json(request).await
    }

    /// Forwards message `id` of `channel`, in server `guild` if any, to
    /// `target`, as Discord's client does: a message with no content of its
    /// own whose reference is a forward. Discord copies the original into
    /// it.
    pub async fn forward(
        &self,
        guild: Option<&str>,
        channel: &str,
        id: &str,
        target: &str,
        nonce: &str,
        silent: bool,
    ) -> Result<Value> {
        let mut body = message_body("", nonce);
        if silent {
            body["flags"] = SUPPRESS_NOTIFICATIONS.into();
        }
        body["message_reference"] = json!({
            "guild_id": guild,
            "channel_id": channel,
            "message_id": id,
            "type": FORWARD,
        });
        let path = format!("/channels/{target}/messages");
        let request = with_json(self.request(Method::POST, &path), &body)
            .header("X-Context-Properties", context("forwarding"));
        self.json(request).await
    }

    /// Edits a message's text; with `keep`, its files become only those
    /// named, by id, as Discord's client sends an edit that took some off.
    pub async fn edit(
        &self,
        channel: &str,
        message: &str,
        content: &str,
        keep: Option<&[String]>,
    ) -> Result<Value> {
        let path = format!("/channels/{channel}/messages/{message}");
        let mut body = json!({"content": content});
        if let Some(keep) = keep {
            body["attachments"] = keep.iter().map(|id| json!({"id": id})).collect();
        }
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Edits a message's text, keeping the files named in `keep` by id and
    /// adding `uploads` after them: each named as a new message names its
    /// uploads, by its place among them, which no file's id can be.
    pub async fn edit_adding(
        &self,
        channel: &str,
        message: &str,
        content: &str,
        keep: &[String],
        uploads: &[Upload],
    ) -> Result<Value> {
        let path = format!("/channels/{channel}/messages/{message}");
        let mut files: Vec<Value> = keep.iter().map(|id| json!({"id": id})).collect();
        if let Value::Array(added) = attachments(uploads) {
            files.extend(added);
        }
        let body = json!({"content": content, "attachments": files});
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
    }

    /// Deletes a message. One Discord no longer has is as good as deleted:
    /// another client, or a moderator, got there first.
    pub async fn delete(&self, channel: &str, message: &str) -> Result<()> {
        match self.delete_there(channel, message).await {
            Err(error)
                if error
                    .downcast_ref::<Refused>()
                    .is_some_and(|refused| refused.0 == StatusCode::NOT_FOUND) =>
            {
                Ok(())
            }
            deleted => deleted,
        }
    }

    /// Deletes a message, and fails with Discord's 404 when it was gone
    /// already: for a purge, which counts those it deleted itself.
    pub async fn delete_there(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}");
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Deletes 2 to 100 messages of one server channel at once, none of
    /// them older than two weeks: Discord takes it from a bot with Manage
    /// Messages there, and refuses it otherwise.
    pub async fn bulk_delete(&self, channel: &str, messages: &[String]) -> Result<()> {
        let path = format!("/channels/{channel}/messages/bulk-delete");
        let body = json!({ "messages": messages });
        self.empty(with_json(self.request(Method::POST, &path), &body))
            .await
    }

    /// Whether this login is a bot's.
    pub fn bot_login(&self) -> bool {
        crate::botlogin::is_bot(&self.token())
    }

    /// Marks a channel read up to `message`, as the official client does
    /// when a channel is on screen.
    pub async fn ack(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}/ack");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        // Days since Discord's epoch.
        let days = (crate::message::snowflake_at(now) >> 22) / 86_400_000;
        let body = json!({"token": null, "last_viewed": days});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// Marks a channel unread from the message after `message`, with
    /// `mentions` of those after it calling on this account, as Mark Unread
    /// in Discord's client does: a manual acknowledgement, which Discord
    /// sends back as `MESSAGE_ACK` with `manual`.
    pub async fn ack_manual(&self, channel: &str, message: &str, mentions: u64) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}/ack");
        let body = json!({"manual": true, "mention_count": mentions});
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// Marks channels read, each up to its message, in one request, as the
    /// official client does for a whole server; at most [`ACK_BULK_LIMIT`].
    pub async fn ack_bulk(&self, reads: &[(String, String)]) -> Result<()> {
        let read_states: Vec<Value> = reads
            .iter()
            .map(|(channel, message)| json!({"channel_id": channel, "message_id": message}))
            .collect();
        let body = json!({"read_states": read_states});
        self.empty(with_json(
            self.request(Method::POST, "/read-states/ack-bulk"),
            &body,
        ))
        .await
    }

    /// Adds or removes this account's reaction; `emoji` is the emoji itself
    /// or `name:id` for a custom one.
    pub async fn react(&self, channel: &str, message: &str, emoji: &str, add: bool) -> Result<()> {
        let path = format!(
            "/channels/{channel}/messages/{message}/reactions/{}/@me?location=Message&type=0",
            encode(emoji)
        );
        let method = if add { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// Adds or removes this account's super reaction (type 1, as Discord's
    /// client sends it); `emoji` is as [`Self::react`] takes it. It takes
    /// Nitro.
    pub async fn super_react(
        &self,
        channel: &str,
        message: &str,
        emoji: &str,
        add: bool,
    ) -> Result<()> {
        let base = format!(
            "/channels/{channel}/messages/{message}/reactions/{}",
            encode(emoji)
        );
        if add {
            self.empty(self.request(Method::PUT, &format!("{base}/@me?location=Message&type=1")))
                .await
        } else {
            self.empty(self.request(
                Method::DELETE,
                &format!("{base}/1/@me?location=Message&burst=true"),
            ))
            .await
        }
    }

    /// Removes `user`'s reaction to a message, which takes Manage Messages
    /// for anyone else's; `emoji` is as [`Self::react`] takes it.
    pub async fn remove_reaction(
        &self,
        channel: &str,
        message: &str,
        emoji: &str,
        user: &str,
    ) -> Result<()> {
        let path = format!(
            "/channels/{channel}/messages/{message}/reactions/{}/0/{user}?location=Message&burst=false",
            encode(emoji)
        );
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Removes every reaction to a message, or with `emoji` (as
    /// [`Self::react`] takes it) every one of that emoji, as Discord's
    /// Remove All Reactions and Remove Reactions do; it takes Manage
    /// Messages.
    pub async fn remove_reactions(
        &self,
        channel: &str,
        message: &str,
        emoji: Option<&str>,
    ) -> Result<()> {
        let mut path = format!("/channels/{channel}/messages/{message}/reactions");
        if let Some(emoji) = emoji {
            let _ = write!(path, "/{}", encode(emoji));
        }
        self.empty(self.request(Method::DELETE, &path)).await
    }

    /// Sets a message's flags, as Discord's client does to remove its
    /// embeds (`SUPPRESS_EMBEDS`): its author's, or anyone's with Manage
    /// Messages.
    pub async fn set_message_flags(&self, channel: &str, message: &str, flags: u64) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}");
        let body = json!({"flags": flags});
        self.json(with_json(self.request(Method::PATCH, &path), &body))
            .await
            .map(drop)
    }

    /// Who reacted to a message with `emoji` (itself, or `name:id` for a
    /// custom one), or with `burst` gave its super reaction, as user
    /// objects: up to `limit`, by user id, after the user `after`. See
    /// <https://docs.discord.com/developers/resources/message#get-reactions>.
    pub async fn reactors(
        &self,
        channel: &str,
        message: &str,
        emoji: &str,
        burst: bool,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Value>> {
        let mut path = format!(
            "/channels/{channel}/messages/{message}/reactions/{}?limit={limit}&type={}",
            encode(emoji),
            u8::from(burst)
        );
        if let Some(after) = after {
            let _ = write!(path, "&after={after}");
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Array(users) => Ok(users),
            other => Err(not_a_list(
                "/channels/:x/messages/:x/reactions/:x",
                None,
                Some(&other),
            )),
        }
    }

    /// The command a message answers, and what was given to it: see
    /// <https://docs.discord.food/resources/message#get-message-interaction-data>.
    pub async fn interaction_data(&self, channel: &str, message: &str) -> Result<Value> {
        let path = format!("/channels/{channel}/messages/{message}/interaction-data");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Votes for `answers` of a message's poll in place of this account's
    /// earlier vote; none takes the vote back.
    pub async fn vote(&self, channel: &str, message: &str, answers: &[u64]) -> Result<()> {
        let path = format!("/channels/{channel}/polls/{message}/answers/@me");
        let body = json!({"answer_ids": answers});
        self.empty(with_json(self.request(Method::PUT, &path), &body))
            .await
    }

    /// Closes this account's poll now. Discord sends the message again,
    /// closed, as a MESSAGE_UPDATE.
    pub async fn end_poll(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/polls/{message}/expire");
        self.empty(self.request(Method::POST, &path)).await
    }

    /// Who voted for `answer` of a message's poll, as user objects: up to
    /// `limit`, at most 100, by user id, after the user `after`.
    pub async fn voters(
        &self,
        channel: &str,
        message: &str,
        answer: u64,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Value>> {
        let mut path =
            format!("/channels/{channel}/polls/{message}/answers/{answer}?limit={limit}");
        if let Some(after) = after {
            let _ = write!(path, "&after={after}");
        }
        match self.json(self.request(Method::GET, &path)).await? {
            Value::Object(mut answer) => match answer.remove("users") {
                Some(Value::Array(users)) => Ok(users),
                users => Err(not_a_list(
                    "/channels/:x/polls/:x/answers/:x",
                    Some("users"),
                    users.as_ref(),
                )),
            },
            other => Err(not_a_list(
                "/channels/:x/polls/:x/answers/:x",
                None,
                Some(&other),
            )),
        }
    }

    /// Pins a message to its channel's pinned messages, or unpins it.
    pub async fn pin(&self, channel: &str, message: &str, pinned: bool) -> Result<()> {
        let path = format!("/channels/{channel}/messages/pins/{message}");
        let method = if pinned { Method::PUT } else { Method::DELETE };
        self.empty(self.request(method, &path)).await
    }

    /// This account's saved messages, as Discord's client lists them for
    /// its inbox's Bookmarks and Reminders: `GET /users/@me/saved-messages`,
    /// whose `results` each hold the message (none once it was deleted, or
    /// can't be seen any more) and its `save_data`: `channel_id`,
    /// `message_id`, `guild_id`, `saved_at` and `due_at`, set for a
    /// reminder.
    pub async fn saved_messages(&self) -> Result<Vec<Value>> {
        let answer = self
            .json(self.request(Method::GET, "/users/@me/saved-messages"))
            .await;
        let mut answer = match answer {
            // Discord hasn't given them to every account: its 404 is about
            // the list, not about a message.
            Err(error)
                if error
                    .downcast_ref::<Refused>()
                    .is_some_and(|refused| refused.0 == StatusCode::NOT_FOUND) =>
            {
                bail!(
                    "Discord doesn't offer Bookmarks to this account. Private Bookmarks, in Security, keeps them on this PC."
                )
            }
            answer => answer?,
        };
        match answer.get_mut("results").map(Value::take) {
            Some(Value::Array(results)) => Ok(results),
            other => Err(not_a_list(
                "/users/@me/saved-messages",
                Some("results"),
                other.as_ref(),
            )),
        }
    }

    /// Bookmarks a message, as Discord's Bookmark Message does: `PUT
    /// /users/@me/saved-messages/{channel}/{message}` with no `due_at`; or
    /// takes the bookmark away with `DELETE` on the same path. Discord
    /// answers with SAVED_MESSAGE_CREATE or SAVED_MESSAGE_DELETE.
    pub async fn bookmark(&self, channel: &str, message: &str, saved: bool) -> Result<()> {
        let path = format!("/users/@me/saved-messages/{channel}/{message}");
        if saved {
            self.empty(with_json(self.request(Method::PUT, &path), &json!({})))
                .await
        } else {
            self.empty(self.request(Method::DELETE, &path)).await
        }
    }

    /// Sets a reminder on a message, as Discord's Remind Me does, or moves
    /// it to another time, as its Snooze Reminder does: `PUT
    /// /users/@me/saved-messages/{channel}/{message}` with `due_at`, an
    /// ISO 8601 time. Discord answers with SAVED_MESSAGE_CREATE; a
    /// reminder is taken away as a bookmark is.
    pub async fn remind(&self, channel: &str, message: &str, due_at: &str) -> Result<()> {
        let path = format!("/users/@me/saved-messages/{channel}/{message}");
        self.empty(with_json(
            self.request(Method::PUT, &path),
            &json!({ "due_at": due_at }),
        ))
        .await
    }

    /// Publishes a message of an announcement channel to the servers that
    /// follow it; Discord answers with the message, flagged CROSSPOSTED,
    /// and sends MESSAGE_UPDATE.
    pub async fn crosspost(&self, channel: &str, message: &str) -> Result<()> {
        let path = format!("/channels/{channel}/messages/{message}/crosspost");
        self.json(self.request(Method::POST, &path)).await.map(drop)
    }

    /// Follows an announcement channel into `webhook_channel`, where a
    /// webhook Discord makes posts what it publishes.
    pub async fn follow_channel(&self, channel: &str, webhook_channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/followers");
        let body = serde_json::json!({ "webhook_channel_id": webhook_channel });
        self.json(with_json(self.request(Method::POST, &path), &body))
            .await
            .map(drop)
    }

    /// A page of a channel's pinned messages, the latest pinned first, up to
    /// [`PAGE`]: those pinned before `before` when it's given; and where the
    /// next page starts, when there is one.
    pub async fn pins(
        &self,
        channel: &str,
        before: Option<&str>,
    ) -> Result<(Vec<Value>, Option<String>)> {
        let mut path = format!("/channels/{channel}/messages/pins?limit={PAGE}");
        if let Some(before) = before {
            let _ = write!(path, "&before={}", encode(before));
        }
        let mut answer = self.json(self.request(Method::GET, &path)).await?;
        let more = answer["has_more"].as_bool().unwrap_or_default();
        match answer.get_mut("items").map(Value::take) {
            Some(Value::Array(items)) => {
                let next = items
                    .last()
                    .filter(|_| more)
                    .and_then(|item| item["pinned_at"].as_str())
                    .map(str::to_owned);
                let messages = items
                    .into_iter()
                    .map(|mut item| item["message"].take())
                    .collect();
                Ok((messages, next))
            }
            other => Err(not_a_list(
                "/channels/:x/messages/pins",
                Some("items"),
                other.as_ref(),
            )),
        }
    }

    /// Discord's answer to a search of messages in `sort`'s order, from the
    /// `offset`th; see [`crate::service::Found`]. With a server, it searches
    /// the server, in the channels `params` names with `channel_id`, or all
    /// of them; without one, the DM `channel`. `params` are the rest of the
    /// query string, such as `content`, `author_id` and `has`, each name
    /// repeated for several values, as Discord's client sends them. After
    /// Discord answered that it's still indexing, `attempts` counts the
    /// answers so far, which the client sends again with each try.
    pub async fn search(
        &self,
        guild: Option<&str>,
        channel: &str,
        params: &[(&str, String)],
        sort: search::Sort,
        offset: u32,
        attempts: u32,
    ) -> Result<Searched> {
        let mut query = String::new();
        for (name, value) in params.iter().chain(&sort.params()) {
            let _ = write!(query, "{name}={}&", encode(value));
        }
        let _ = write!(query, "offset={offset}");
        if attempts > 0 {
            let _ = write!(query, "&attempts={attempts}");
        }
        let path = match guild {
            Some(guild) => format!("/guilds/{guild}/messages/search?{query}"),
            None => format!("/channels/{channel}/messages/search?{query}"),
        };
        let response = self.execute(self.request(Method::GET, &path)).await?;
        if response.status() == StatusCode::ACCEPTED {
            // The client reads whole seconds from the header, as parseInt.
            let seconds = response
                .headers()
                .get(header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| {
                    let digits = value.trim().split('.').next()?;
                    digits.parse::<u64>().ok()
                });
            return Ok(Searched::Indexing(seconds));
        }
        understood(response, self.stall).await.map(Searched::Page)
    }

    /// Shows others that this account is typing in `channel`.
    pub async fn typing(&self, channel: &str) -> Result<()> {
        let path = format!("/channels/{channel}/typing");
        self.empty(self.request(Method::POST, &path)).await
    }
}

/// A new message's body as Discord's client sends it, before attachments
/// and a reply. With `enforce_nonce`, one sent again because its answer was
/// lost isn't posted twice: Discord gives back the one it has.
fn message_body(content: &str, nonce: &str) -> Value {
    json!({
        "mobile_network_type": "unknown",
        "content": content,
        "nonce": nonce,
        "enforce_nonce": true,
        "tts": false,
        "flags": 0,
    })
}

/// Uploaded files as a message's `attachments` name them.
fn attachments(uploads: &[Upload]) -> Value {
    uploads
        .iter()
        .enumerate()
        .map(|(index, upload)| {
            let mut attachment = json!({
                "id": index.to_string(),
                "filename": upload.filename,
                "uploaded_filename": upload.uploaded_filename,
            });
            if let Some(description) = &upload.description {
                attachment["description"] = description.as_str().into();
            }
            if let Some(voice) = &upload.voice {
                attachment["duration_secs"] = voice.duration_secs.into();
                attachment["waveform"] = voice.waveform.as_str().into();
            }
            attachment
        })
        .collect()
}

/// A forum post as Discord's client asks for one: the thread, and its
/// first message nested in it, which carries no nonce.
pub(super) fn post_body(
    title: &str,
    archive_after: u16,
    tags: &[String],
    content: &str,
    uploads: &[Upload],
) -> Value {
    let mut message = json!({ "content": content });
    if !uploads.is_empty() {
        message["attachments"] = attachments(uploads);
    }
    json!({
        "name": title,
        "auto_archive_duration": archive_after,
        "applied_tags": tags,
        "message": message,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_poll_goes_as_discords_client_sends_it() {
        use super::{NewAnswer, NewPoll};
        let answer = |text: &str, emoji: Option<&str>| NewAnswer {
            text: text.into(),
            emoji: emoji.map(Into::into),
        };
        let poll = NewPoll {
            question: "Lunch?".into(),
            answers: vec![
                answer("Pizza", Some("🍕")),
                answer("Soup", Some("talk:77")),
                answer("Salad", None),
            ],
            hours: 24,
            multiselect: true,
        };
        assert_eq!(
            poll.body(),
            serde_json::json!({
                "question": {"text": "Lunch?"},
                "answers": [
                    {"poll_media": {"text": "Pizza", "emoji": {"name": "🍕"}}},
                    {"poll_media": {"text": "Soup", "emoji": {"id": "77", "name": ""}}},
                    {"poll_media": {"text": "Salad"}},
                ],
                "allow_multiselect": true,
                "duration": 24,
                "layout_type": 1,
            })
        );
    }

    #[test]
    fn a_files_description_goes_beside_its_upload() {
        let upload = super::Upload {
            filename: "cat.png".into(),
            uploaded_filename: "uploads/1/cat.png".into(),
            description: Some("A cat asleep".into()),
            voice: None,
        };
        assert_eq!(
            super::attachments(&[upload]),
            serde_json::json!([{ "id": "0", "filename": "cat.png",
                "uploaded_filename": "uploads/1/cat.png", "description": "A cat asleep" }])
        );
    }

    #[test]
    fn a_forum_post_nests_its_first_message() {
        let upload = super::Upload {
            filename: "crash.png".into(),
            uploaded_filename: "uploads/1/crash.png".into(),
            description: None,
            voice: None,
        };
        assert_eq!(
            super::post_body("Crash", 4320, &["7".into()], "It closes.", &[upload]),
            serde_json::json!({
                "name": "Crash",
                "auto_archive_duration": 4320,
                "applied_tags": ["7"],
                "message": {
                    "content": "It closes.",
                    "attachments": [
                        { "id": "0", "filename": "crash.png", "uploaded_filename": "uploads/1/crash.png" },
                    ],
                },
            })
        );
    }

    /// A message sent again after its answer was lost isn't posted twice.
    #[test]
    fn a_message_goes_with_its_nonce_enforced() {
        let body = super::message_body("hi", "7");
        assert_eq!(body["nonce"], "7");
        assert_eq!(body["enforce_nonce"], true);
    }
}
