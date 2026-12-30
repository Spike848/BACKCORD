//! Reading, sending and changing messages: history, pins, reactions, polls,
//! forwards, bookmarks.

use super::*;

/// Someone who reacted to a message, as a list of them shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reactor {
    pub id: String,
    /// Their name where the message is: a server nickname, a display name
    /// or a username.
    pub name: String,
    pub username: String,
    pub avatar: String,
    /// It's this account.
    pub me: bool,
}

impl Discord {
    /// A server pointed at, not on screen: Discord is asked to send its
    /// calls' comings and goings live, as for one opened, which a large
    /// server otherwise only sums up now and then.
    pub fn peek(&self, guild: &str) {
        let _ = self.requests.send(Request::Peek {
            guild: guild.into(),
        });
    }

    /// The servers with a chat window open, in place of those given before:
    /// Discord is asked to send their messages for as long as they are, which
    /// a large server otherwise sends only to who has it on screen.
    pub fn hear(&self, guilds: Vec<String>) {
        let _ = self.requests.send(Request::Hear { guilds });
    }

    /// Marks a channel read in BACKCORD, and on Discord too with `sync`.
    pub fn mark_read(&self, guild: &str, channel: &str, sync: bool) {
        let _ = self.requests.send(Request::MarkRead {
            guild: guild.into(),
            channel: channel.into(),
            sync,
        });
    }

    /// Marks a channel unread in BACKCORD after the message `last`, with
    /// `mentions` of those after it calling on this account, and on Discord
    /// too with `sync`, as Mark Unread in Discord's client does.
    pub fn mark_unread(&self, channel: &str, last: u64, mentions: u64, sync: bool) {
        let _ = self.requests.send(Request::MarkUnread {
            channel: channel.into(),
            last,
            mentions,
            sync,
        });
    }

    /// A page of a channel's messages.
    pub async fn history(&self, guild: &str, channel: &str, span: Span<'_>) -> Result<Page> {
        let around = match span {
            Span::Around(id) => id.parse::<u64>().ok(),
            _ => None,
        };
        // As many as were asked for, Better Backreading's count or the usual.
        let page = api::page();
        let values = self.api.messages(channel, span).await?;
        // The open channel shows them again once their authors arrive.
        let (mut messages, _) = self.learn(guild, &values, false);
        messages.sort_by_key(Message::order);
        let ids = || {
            values
                .iter()
                .filter_map(|value| value["id"].as_str()?.parse::<u64>().ok())
        };
        // Discord sends up to half a page from before the snowflake and
        // half from it on. Its client takes fewer than that before it, less
        // one, as the channel's start, and fewer from it on as its newest.
        let (full, newest) = match around {
            Some(around) => {
                let before = ids().filter(|&id| id < around).count();
                (
                    before + 1 >= page.div_ceil(2),
                    values.len() - before < page / 2,
                )
            }
            None => (values.len() >= page, false),
        };
        Ok(Page {
            messages,
            oldest: ids().min(),
            full,
            newest,
        })
    }

    /// The quote of the message `id` a reply answers, learning its author,
    /// or none once it's gone.
    pub async fn original(&self, guild: &str, channel: &str, id: &str) -> Result<Option<Reply>> {
        let Some(original) = self.api.message(channel, id).await? else {
            return Ok(None);
        };
        self.learn(guild, std::slice::from_ref(&original), false);
        Ok(Some(Reply::of(&original)))
    }

    /// The message `id` of a server's channel, or with [`PRIVATE`] a DM,
    /// which a message links to, learning its author; none once it's gone.
    /// Discord refuses one in a channel this account can't read.
    pub async fn linked_message(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
    ) -> Result<Option<Message>> {
        let Some(linked) = self.api.message(channel, id).await? else {
            return Ok(None);
        };
        Ok(self
            .learn_authors(guild, std::slice::from_ref(&linked))
            .await
            .pop())
    }

    /// Messages from a server's channel, or with [`PRIVATE`] a DM, learning
    /// their authors. Messages fetched over HTTP carry no server profiles,
    /// so the nicknames, server avatars and roles of authors not known yet
    /// are asked for; they arrive as [`Live::Names`], and with `wait` the
    /// receiver returned, if any, hears when.
    pub(super) fn learn(
        &self,
        guild: &str,
        values: &[serde_json::Value],
        wait: bool,
    ) -> (Vec<Message>, Option<oneshot::Receiver<Vec<String>>>) {
        let server = server(guild);
        let mut unknown = HashSet::new();
        {
            let mut names = self.write_names();
            for value in values {
                names.learn_message(server, value);
                if let (Some(guild), Some(author)) = (server, value["author"]["id"].as_str())
                    && !names.knows_member(guild, author)
                {
                    unknown.insert(author.to_owned());
                }
            }
        }
        let mut arrived = None;
        if !unknown.is_empty() {
            let reply = wait.then(|| {
                let (reply, receiver) = oneshot::channel();
                arrived = Some(receiver);
                reply
            });
            let _ = self.requests.send(Request::Members {
                guild: guild.into(),
                users: unknown.into_iter().collect(),
                reply,
            });
        }
        (values.iter().filter_map(message::parse).collect(), arrived)
    }

    /// [`Self::learn`], waiting a while for the authors' server profiles,
    /// for messages shown once rather than kept up to date.
    pub(super) async fn learn_authors(
        &self,
        guild: &str,
        values: &[serde_json::Value],
    ) -> Vec<Message> {
        let (messages, arrived) = self.learn(guild, values, true);
        if let Some(arrived) = arrived {
            let _ = tokio::time::timeout(SEARCH_TIMEOUT, arrived).await;
        }
        messages
    }

    /// Who reacted to the message `id` with `emoji`, in the API's form: up
    /// to `limit`, by user id, after the user `after`, named as
    /// [`Self::people`] names them.
    pub async fn reactors(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
        emoji: &str,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Reactor>> {
        let users = self
            .api
            .reactors(channel, id, emoji, false, after, limit)
            .await?;
        Ok(self.people(guild, &users).await)
    }

    /// Who gave the message `id` a super reaction with `emoji`, as
    /// [`Self::reactors`] lists who reacted.
    pub async fn super_reactors(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
        emoji: &str,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Reactor>> {
        let users = self
            .api
            .reactors(channel, id, emoji, true, after, limit)
            .await?;
        Ok(self.people(guild, &users).await)
    }

    /// Who voted for `answer` of the poll of the message `id`, as
    /// [`Self::reactors`] lists who reacted.
    pub async fn voters(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
        answer: u64,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Reactor>> {
        let users = self.api.voters(channel, id, answer, after, limit).await?;
        Ok(self.people(guild, &users).await)
    }

    /// Votes for `answers` of a message's poll; none takes the vote back.
    pub async fn vote(&self, channel: &str, id: &str, answers: &[u64]) -> Result<()> {
        self.api.vote(channel, id, answers).await
    }

    /// Closes this account's poll now.
    pub async fn end_poll(&self, channel: &str, id: &str) -> Result<()> {
        self.api.end_poll(channel, id).await
    }

    /// The options given to the command the message `id` answers, by name,
    /// as [`crate::commands::used_options`] writes them.
    pub async fn used_options(&self, channel: &str, id: &str) -> Result<Vec<(String, String)>> {
        let data = self.api.interaction_data(channel, id).await?;
        Ok(crate::commands::used_options(&data))
    }

    /// A channel's pinned messages, the latest pinned first: a server's
    /// channel, or with [`PRIVATE`] a DM.
    pub async fn pins(&self, guild: &str, channel: &str) -> Result<Vec<Message>> {
        Ok(self.pins_page(guild, channel, None).await?.0)
    }

    /// A page of a channel's pinned messages, as [`Self::pins`] gives the
    /// first: those pinned before `before`, and where the next page starts,
    /// when there is one.
    pub async fn pins_page(
        &self,
        guild: &str,
        channel: &str,
        before: Option<&str>,
    ) -> Result<(Vec<Message>, Option<String>)> {
        let (values, next) = self.api.pins(channel, before).await?;
        Ok((self.learn_authors(guild, &values).await, next))
    }

    /// Makes a group DM with `users`; returns its channel id. The DM list
    /// has it once Discord's CHANNEL_CREATE arrives.
    pub async fn create_group(&self, users: &[String]) -> Result<String> {
        self.api.create_group(users).await
    }

    /// Adds `users` to a group DM, one at a time, as Discord's client does.
    pub async fn add_to_group(&self, channel: &str, users: &[String]) -> Result<()> {
        for user in users {
            automate::expect_member(channel, user);
            self.api.add_recipient(channel, user).await?;
        }
        Ok(())
    }

    /// Sends a message, or a reply in the same channel as `options` says,
    /// with files given as their names and contents.
    pub async fn send(
        &self,
        guild: &str,
        channel: &str,
        content: &str,
        options: crate::api::Sending<'_>,
        files: Vec<crate::api::NewFile>,
    ) -> Result<Message> {
        self.send_with(guild, channel, content, options, files, None)
            .await
    }

    /// Where a message that may go more than once keeps the files that went,
    /// for [`Self::send_keeping`].
    pub fn keep_files(&self) -> crate::api::Kept {
        crate::api::Kept::new(Arc::clone(&self.api))
    }

    /// [`Self::send`], keeping the files that went in `kept` when it fails,
    /// and not sending again those already there, whose contents in `files`
    /// may be empty.
    pub async fn send_keeping(
        &self,
        guild: &str,
        channel: &str,
        content: &str,
        options: crate::api::Sending<'_>,
        files: Vec<crate::api::NewFile>,
        kept: &crate::api::Kept,
    ) -> Result<Message> {
        self.send_with(guild, channel, content, options, files, Some(kept))
            .await
    }

    async fn send_with(
        &self,
        guild: &str,
        channel: &str,
        content: &str,
        options: crate::api::Sending<'_>,
        files: Vec<crate::api::NewFile>,
        kept: Option<&crate::api::Kept>,
    ) -> Result<Message> {
        let started = std::time::Instant::now();
        let attachments = files.len();
        let (files, descriptions): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| ((file.name, file.data), file.description))
            .unzip();
        let uploads = self
            .upload_with(channel, files, options.progress, kept)
            .await;
        let (uploads, sizes): (Vec<_>, Vec<_>) = match uploads {
            Ok(mut uploads) => {
                for ((upload, _), description) in uploads.iter_mut().zip(descriptions) {
                    upload.description = description.filter(|text| !text.trim().is_empty());
                }
                uploads.into_iter().unzip()
            }
            Err(error) => {
                message_failed(channel, &error);
                return Err(crate::api::unposted(error));
            }
        };
        let sent = self
            .api
            .send(server(guild), channel, content, options, &uploads)
            .await;
        match &sent {
            Ok(_) => crate::devtools::event(
                crate::devtools::Kind::Event,
                "message_sent",
                "Composer",
                &[
                    ("channel_id", channel.to_owned()),
                    ("length", content.chars().count().to_string()),
                    ("attachments", attachments.to_string()),
                    ("ms", started.elapsed().as_millis().to_string()),
                ],
            ),
            Err(error) => message_failed(channel, error),
        }
        match kept {
            Some(kept) if sent.is_ok() => kept.taken(),
            Some(kept) => kept.keep(uploads.into_iter().zip(sizes).map(Some).collect()),
            None if sent.is_ok() => {}
            None => self.discard(uploads),
        }
        let value = sent?;
        self.write_names().learn_message(server(guild), &value);
        message::parse(&value).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Sends a voice message, as Discord's apps do: its Ogg Opus
    /// `recording` uploaded as `voice-message.ogg`, then a message of it
    /// alone, flagged IS_VOICE_MESSAGE, with how long it plays and its
    /// waveform; a reply as `options` says.
    pub async fn send_voice_message(
        &self,
        guild: &str,
        channel: &str,
        options: crate::api::Sending<'_>,
        recording: impl Into<crate::upload_progress::Contents>,
        clip: crate::api::VoiceClip,
    ) -> Result<Message> {
        let mut upload = self
            .api
            .upload(channel, crate::api::VOICE_MESSAGE_FILE, recording, None)
            .await
            .map_err(crate::api::unposted)?;
        upload.voice = Some(clip);
        let uploads = [upload];
        let sent = self
            .api
            .send(server(guild), channel, "", options, &uploads)
            .await;
        if sent.is_err() {
            self.discard(uploads.into());
        }
        let value = sent?;
        self.write_names().learn_message(server(guild), &value);
        message::parse(&value).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Uploads files for a message in `channel`, given as their names and
    /// contents, all at once as Discord's client does, counted into
    /// `progress`; if one fails, the others stop and are thrown away.
    pub(super) async fn upload(
        &self,
        channel: &str,
        files: Vec<(String, impl Into<crate::upload_progress::Contents>)>,
        progress: Option<&std::sync::Arc<crate::upload_progress::Progress>>,
    ) -> Result<Vec<crate::api::Upload>> {
        let went = self.upload_with(channel, files, progress, None).await?;
        Ok(went.into_iter().map(|(upload, _)| upload).collect())
    }

    /// [`Self::upload`], each with its size, but for the files `kept` has;
    /// if one fails it keeps the others.
    async fn upload_with(
        &self,
        channel: &str,
        files: Vec<(String, impl Into<crate::upload_progress::Contents>)>,
        progress: Option<&std::sync::Arc<crate::upload_progress::Progress>>,
        kept: Option<&crate::api::Kept>,
    ) -> Result<Vec<crate::api::Went>> {
        let files = files
            .into_iter()
            .map(|(name, data)| (name, data.into()))
            .collect();
        let went = kept.map(crate::api::Kept::went).unwrap_or_default();
        let uploaded = self
            .api
            .upload_all(channel, files, went, kept.is_some(), progress)
            .await;
        uploaded.map_err(|(error, went)| {
            match kept {
                Some(kept) => kept.keep(went),
                None => {
                    let went = went.into_iter().flatten();
                    self.discard(went.map(|(upload, _)| upload).collect());
                }
            }
            error
        })
    }

    /// Throws away uploads no message took, on their own: nothing waits.
    pub(super) fn discard(&self, uploads: Vec<crate::api::Upload>) {
        crate::api::discard_apart(&self.api, uploads);
    }

    /// Posts in a server's forum, as Discord's client does: a post named
    /// `title` with the forum's tags by id, archiving after the forum's
    /// default quiet, or three days, and a first message of `content` and
    /// files, each with its name, contents and description, uploaded to the
    /// forum.
    /// Returns the post's id; it lists once Discord's THREAD_CREATE comes.
    pub async fn post_in_forum(
        &self,
        guild: &str,
        forum: &str,
        title: &str,
        tags: &[String],
        content: &str,
        files: Vec<crate::api::NewFile>,
    ) -> Result<String> {
        let archive_after = {
            let snapshot = self.snapshots.borrow();
            let forum = snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .and_then(|server| server.channel(forum))
                .ok_or_else(|| anyhow!("BACKCORD doesn't know that forum."))?;
            match forum.archive_after {
                0 => DEFAULT_ARCHIVE,
                minutes => minutes,
            }
        };
        let (files, descriptions): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| ((file.name, file.data), file.description))
            .unzip();
        let mut uploads = self.upload(forum, files, None).await?;
        for (upload, description) in uploads.iter_mut().zip(descriptions) {
            upload.description = description.filter(|text| !text.trim().is_empty());
        }
        let posted = self
            .api
            .create_post(forum, title, archive_after, tags, content, &uploads)
            .await;
        if posted.is_err() {
            self.discard(uploads);
        }
        posted?["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Posts a poll in `channel`, of `guild`. The gateway shows it.
    pub async fn send_poll(
        &self,
        guild: &str,
        channel: &str,
        poll: &crate::api::NewPoll,
    ) -> Result<()> {
        let nonce = crate::message::nonce();
        let sent = self.api.send_poll(channel, poll, &nonce).await?;
        self.write_names().learn_message(server(guild), &sent);
        Ok(())
    }

    /// Forwards message `id` of `channel`, in `guild`, to `target`, in
    /// `target_guild`, as Discord's client does; `silent` notifies nobody.
    /// The gateway shows it.
    pub async fn forward(
        &self,
        (guild, channel, id): (&str, &str, &str),
        (target_guild, target): (&str, &str),
        silent: bool,
    ) -> Result<()> {
        let nonce = crate::message::nonce();
        self.forward_as((guild, channel, id), (target_guild, target), silent, &nonce)
            .await
    }

    /// [`Self::forward`] with the caller's nonce: the same one when it goes
    /// again, so Discord doesn't post it twice.
    pub async fn forward_as(
        &self,
        (guild, channel, id): (&str, &str, &str),
        (target_guild, target): (&str, &str),
        silent: bool,
        nonce: &str,
    ) -> Result<()> {
        let sent = self
            .api
            .forward(server(guild), channel, id, target, nonce, silent)
            .await?;
        self.write_names()
            .learn_message(server(target_guild), &sent);
        Ok(())
    }

    /// Sends the text added to a forward after it, as a message of its own:
    /// Discord takes no text with a forward.
    pub async fn send_forward_note(
        &self,
        (guild, channel): (&str, &str),
        note: &str,
        silent: bool,
    ) -> Result<()> {
        let nonce = crate::message::nonce();
        let sent = self
            .api
            .send_from("forwarding", channel, note, &nonce, silent)
            .await?;
        self.write_names().learn_message(server(guild), &sent);
        Ok(())
    }

    pub async fn edit(
        &self,
        channel: &str,
        id: &str,
        content: &str,
        keep: Option<&[String]>,
    ) -> Result<Message> {
        let value = self.api.edit(channel, id, content, keep).await?;
        message::parse(&value).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Edits a message's text and adds `files` to it, after those of its
    /// files named in `keep`, by id: each uploaded to Discord's storage as
    /// a new message's are, then named in the edit's `attachments`. Uploads
    /// the edit didn't take are thrown away.
    pub async fn edit_adding(
        &self,
        channel: &str,
        id: &str,
        content: &str,
        keep: &[String],
        files: Vec<crate::api::NewFile>,
    ) -> Result<Message> {
        let (files, descriptions): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| ((file.name, file.data), file.description))
            .unzip();
        let mut uploads = self.upload(channel, files, None).await?;
        for (upload, description) in uploads.iter_mut().zip(descriptions) {
            upload.description = description.filter(|text| !text.trim().is_empty());
        }
        let edited = self
            .api
            .edit_adding(channel, id, content, keep, &uploads)
            .await;
        if edited.is_err() {
            self.discard(uploads);
        }
        message::parse(&edited?).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    pub async fn delete(&self, channel: &str, id: &str) -> Result<()> {
        self.api.delete(channel, id).await
    }

    /// Deletes 2 to 100 messages of a server channel at once; see
    /// [`crate::api::Api::bulk_delete`].
    pub async fn bulk_delete(&self, channel: &str, ids: &[String]) -> Result<()> {
        self.api.bulk_delete(channel, ids).await
    }

    /// Whether this account signed in as a bot, which alone may delete
    /// messages in bulk.
    pub fn bot_login(&self) -> bool {
        self.api.bot_login()
    }

    /// Pins a message, or unpins it. The gateway's MESSAGE_UPDATE says so too.
    pub async fn pin(&self, channel: &str, id: &str, pinned: bool) -> Result<()> {
        self.api.pin(channel, id, pinned).await
    }

    /// This account's saved messages, bookmarks and reminders, each with
    /// its message, if it's still there, and its `save_data`.
    pub async fn saved_messages(&self) -> Result<Vec<Value>> {
        self.api.saved_messages().await
    }

    /// Bookmarks a message, or takes its bookmark away.
    pub async fn bookmark(&self, channel: &str, id: &str, saved: bool) -> Result<()> {
        self.api.bookmark(channel, id, saved).await
    }

    /// Sets a reminder on a message, due at `due_at` (ISO 8601), or moves
    /// its reminder there.
    pub async fn remind(&self, channel: &str, id: &str, due_at: &str) -> Result<()> {
        self.api.remind(channel, id, due_at).await
    }

    /// Publishes a message of an announcement channel to the servers that
    /// follow it, as its Publish does.
    pub async fn publish(&self, channel: &str, id: &str) -> Result<()> {
        self.api.crosspost(channel, id).await
    }

    /// Follows an announcement channel into a text channel of a server
    /// this account manages webhooks in, as its Follow dialog does.
    pub async fn follow_announcements(&self, channel: &str, into: &str) -> Result<()> {
        self.api.follow_channel(channel, into).await
    }

    /// Removes someone's reaction, as a moderator; `emoji` is in the API's
    /// form.
    pub async fn remove_reaction(
        &self,
        channel: &str,
        id: &str,
        emoji: &str,
        user: &str,
    ) -> Result<()> {
        self.api.remove_reaction(channel, id, emoji, user).await
    }

    /// Removes every reaction to a message, or every one of `emoji`, in
    /// the API's form, as a moderator.
    pub async fn remove_reactions(
        &self,
        channel: &str,
        id: &str,
        emoji: Option<&str>,
    ) -> Result<()> {
        self.api.remove_reactions(channel, id, emoji).await
    }

    /// Removes a message's embeds for everyone, keeping its other flags.
    pub async fn suppress_embeds(&self, channel: &str, id: &str, flags: u64) -> Result<()> {
        self.api
            .set_message_flags(channel, id, flags | crate::message::SUPPRESS_EMBEDS)
            .await
    }

    /// Adds or removes this account's reaction; `emoji` is in the API's form.
    pub async fn react(&self, channel: &str, id: &str, emoji: &str, add: bool) -> Result<()> {
        self.api.react(channel, id, emoji, add).await
    }

    /// Adds or removes this account's super reaction, as [`Self::react`] does
    /// a plain one.
    pub async fn super_react(&self, channel: &str, id: &str, emoji: &str, add: bool) -> Result<()> {
        self.api.super_react(channel, id, emoji, add).await
    }

    /// Shows others that this account is typing in `channel`, for about ten seconds.
    pub async fn typing(&self, channel: &str) -> Result<()> {
        self.api.typing(channel).await
    }
}
