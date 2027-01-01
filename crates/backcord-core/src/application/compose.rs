//! The composer: drafts, replies and edits, mentions, files and sending.

use super::*;

impl Application {
    pub(super) fn edit_last(&mut self) -> Vec<Effect> {
        // Up in an empty option of a command being written, or in the `/`
        // picker, is the command's.
        if self.state.command_draft().is_some() || self.state.slash_query().is_some() {
            return vec![];
        }
        // An edit under way, changed, isn't thrown away for another.
        if self.state.edit().is_some_and(|edit| {
            edit.text != edit.original || !edit.added.is_empty() || !edit.removed.is_empty()
        }) {
            return vec![];
        }
        match self.state.last_own_editable() {
            Some(item) => self.dispatch(Action::Edit(item)),
            None => vec![],
        }
    }

    pub(super) fn mention_query(&mut self, query: Option<(char, String)>) -> Vec<Effect> {
        self.mentions_found = None;
        self.state.mention_query.clone_from(&query);
        // Discord servers list only some members; ask for the rest by name.
        let (Some(room), Some(('@', query))) = (self.state.selected.clone(), query) else {
            return vec![];
        };
        let in_server =
            discord::parse_room(&room).is_some_and(|(guild, _)| guild != discord::DM_GUILD);
        if self.state.preview
            || !in_server
            || query.is_empty()
            || self.searched.contains(&query.to_lowercase())
        {
            return vec![];
        }
        let found = self.state.mention_suggestions();
        let known = found
            .iter()
            .filter(|candidate| !candidate.group && crate::mention::starts(candidate, &query))
            .count();
        self.mentions_found = Some(found);
        if known >= MENTION_SUGGESTIONS {
            return vec![];
        }
        self.searched.insert(query.to_lowercase());
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SearchMembers { room, query },
        ))]
    }

    /// [`AppState::mention_suggestions`] as the [`Action::MentionQuery`] just
    /// dispatched worked them out, when it had to: asked for right after it,
    /// before anything they come from can change.
    pub fn take_mentions_found(&mut self) -> Option<Vec<Candidate>> {
        self.mentions_found.take()
    }

    pub(super) fn set_draft(&mut self, body: String) -> Vec<Effect> {
        match self.state.selected.clone() {
            Some(room) => self.write_in(&room, body),
            None => vec![],
        }
    }

    /// What the composer of a room on screen, the selected one or the one
    /// beside, holds now.
    pub(super) fn write_in(&mut self, room: &str, body: String) -> Vec<Effect> {
        // `/` opens the app command picker; with a command being written,
        // the text is its focused option's. See application/slash.rs.
        match self.slash_draft(room, &body) {
            Some(mut effects) if !self.writes_command_in(room) => {
                effects.extend(self.set_draft_in(room.to_owned(), body));
                effects
            }
            Some(effects) => effects,
            None => self.set_draft_in(room.to_owned(), body),
        }
    }

    /// Changes the draft of a room on screen: the selected one, or the
    /// thread beside it.
    pub(super) fn set_draft_in(&mut self, id: String, body: String) -> Vec<Effect> {
        if self
            .state
            .drafts
            .get(&id)
            .map_or(body.is_empty(), |draft| draft == &body)
        {
            return vec![];
        }
        self.state.drafts.insert(id.clone(), body.clone());
        if self.state.preview {
            vec![]
        } else {
            let typing = !body.trim().is_empty();
            vec![
                Effect::Backend(Command::Typing {
                    room: id.clone(),
                    typing,
                }),
                Effect::Backend(Command::SaveDraft { room: id, body }),
            ]
        }
    }

    /// The window came back in front: another BACKCORD on this login may have
    /// changed or sent the open room's draft meanwhile.
    pub(super) fn draft_refocused(&self, focused: bool) -> Vec<Effect> {
        if !focused || self.state.preview || !self.state.discord_linked {
            return vec![];
        }
        self.state
            .selected
            .clone()
            .filter(|room| Network::of(room) == Network::Discord)
            .map(|room| Effect::Backend(Command::Discord(DiscordCommand::DraftAgain { room })))
            .into_iter()
            .collect()
    }

    /// Takes in a draft another BACKCORD on this login changed, unless it was
    /// changed here too, is on its way, or is part of a reply or an edit.
    pub(super) fn draft_elsewhere(&mut self, room: String, was: &str, body: String) {
        if self.state.drafts.get(&room).is_none_or(|here| here != was)
            || self.state.sending.as_ref() == Some(&room)
            || self.state.compose.contains_key(&room)
            || self.sendguard_holds(&room)
        {
            return;
        }
        if body.is_empty() {
            self.state.drafts.remove(&room);
        } else {
            self.state.drafts.insert(room, body);
        }
        // The quick switcher lists it under Drafts.
        if self.state.switcher.is_some() {
            self.state.switcher_found += 1;
        }
    }

    pub(super) fn reply(&mut self, item: String) -> Vec<Effect> {
        let (Some(id), Some(message)) = (
            self.state.room_of(&item).cloned(),
            self.state.message(&item),
        ) else {
            return vec![];
        };
        if !message.can_reply || !self.state.can_write_in(&id) {
            return vec![];
        }
        let (body, emoji) = chat::reply_snippet(&message.quoted(), message.emoji.clone());
        let reply = Compose::Reply {
            item,
            author: message.author.clone(),
            body,
            emoji,
            // Reply Ping Control, in Extra Features: by whom it answers.
            ping: crate::extras::reply_ping_for(
                discord::sender_user(&message.sender),
                self.state.reply_ping,
            ),
        };
        self.state.compose.insert(id, reply);
        vec![]
    }

    /// A message that didn't go, back in its room's composer to be changed:
    /// its text before what's written there, and its reply unless another is
    /// open. It's cancelled, so it doesn't go too.
    pub(super) fn take_back(&mut self, item: String) -> Vec<Effect> {
        let waits = self.state.unsent.iter().any(|unsent| {
            unsent.item == item && unsent.editable && unsent.delivery != chat::Delivery::Sending
        });
        let (Some(room), Some(message)) = (
            self.state.room_of(&item).cloned(),
            self.state.message(&item),
        ) else {
            return vec![];
        };
        let text = self.state.as_typed(message);
        if !waits || text.trim().is_empty() || !self.state.can_write_in(&room) {
            return vec![];
        }
        // Discord's flag of a message sent without a notification.
        let text = if message.flags & (1 << 12) != 0 {
            format!("@silent {text}")
        } else {
            text
        };
        let original = message.reply.as_ref().and_then(|reply| reply.item.clone());
        let mut effects = self.queue_action(item, |room, item| Command::Cancel { room, item });
        if let Some(original) = original
            && !self.state.compose.contains_key(&room)
        {
            effects.extend(self.reply(original));
        }
        self.leave_command(&room);
        let text = match self.state.drafts.get(&room) {
            Some(written) if !written.trim().is_empty() => format!("{text}\n{written}"),
            _ => text,
        };
        effects.extend(self.set_draft_in(room, text));
        effects
    }

    /// Opens a message of this account's for editing in place, in a field of
    /// its own: the room's draft and any reply stay as they are.
    pub(super) fn begin_edit(&mut self, item: String) -> Vec<Effect> {
        let (Some(room), Some(message)) = (
            self.state.room_of(&item).cloned(),
            self.state.message(&item),
        ) else {
            return vec![];
        };
        if !message.can_edit || !self.state.can_write_in(&room) {
            return vec![];
        }
        // Being edited already: what was written stays.
        if self
            .state
            .edit
            .as_ref()
            .is_some_and(|edit| edit.item == item)
        {
            return vec![];
        }
        let (text, own_files) = (self.state.as_typed(message), message.own_files);
        self.state.edit = Some(Editing {
            room,
            item,
            original: text.clone(),
            text,
            own_files,
            removed: Vec::new(),
            added: Vec::new(),
            silent: false,
        });
        vec![]
    }

    /// Silent Edit: an edit of a message of this account's with no files,
    /// saved as a new message in its place. One with files keeps the plain
    /// edit, as resending would lose them.
    pub(super) fn begin_silent_edit(&mut self, item: String) -> Vec<Effect> {
        if self
            .state
            .message(&item)
            .is_some_and(|message| !message.attachments.is_empty())
        {
            self.state.notice = Some("Silent Edit can't resend a message's files.".into());
            return vec![];
        }
        let effects = self.begin_edit(item.clone());
        // One that couldn't open leaves another message's edit as it was:
        // made silent, saving that one would send it again and delete it.
        if let Some(edit) = self.state.edit.as_mut().filter(|edit| edit.item == item) {
            edit.silent = true;
        }
        effects
    }

    /// Takes a file off the edited message, or puts it back: only its own
    /// files, and never the last of them while the text is empty, which
    /// would leave nothing to show.
    pub(super) fn toggle_edit_file(&mut self, at: usize) -> Vec<Effect> {
        let Some(edit) = &self.state.edit else {
            return vec![];
        };
        let own = self
            .state
            .message(&edit.item)
            .map_or(0, |message| message.own_files);
        if at >= own {
            return vec![];
        }
        let Some(edit) = &mut self.state.edit else {
            return vec![];
        };
        if let Some(found) = edit.removed.iter().position(|taken| *taken == at) {
            edit.removed.remove(found);
        } else if edit.removed.len() + 1 < own
            || !edit.text.trim().is_empty()
            || !edit.added.is_empty()
        {
            edit.removed.push(at);
        }
        vec![]
    }

    pub(super) fn set_edit_text(&mut self, text: String) -> Vec<Effect> {
        if let Some(edit) = &mut self.state.edit {
            edit.text = text;
        }
        vec![]
    }

    /// Closes the edit, and the question about deleting its message if that
    /// was asked.
    pub(super) fn cancel_edit(&mut self) -> Vec<Effect> {
        if let Some(edit) = self.state.edit.take()
            && self.state.confirm_delete.as_ref() == Some(&edit.item)
        {
            self.state.confirm_delete = None;
        }
        vec![]
    }

    /// Saves the edit. Text that didn't change closes it without asking
    /// Discord; no text at all asks whether to delete the message, unless
    /// files stay on it, which an empty text may be left with.
    pub(super) fn save_edit(&mut self) -> Vec<Effect> {
        let Some(edit) = self.state.edit.clone() else {
            return vec![];
        };
        // A silent edit goes as a message, which waits for the one before.
        let waits = if edit.silent {
            self.state.sending.is_some()
        } else {
            self.state.saves(&edit.item)
        };
        if waits || !self.state.can_write_in(&edit.room) {
            return vec![];
        }
        if edit.text.trim() == edit.original.trim()
            && edit.removed.is_empty()
            && edit.added.is_empty()
        {
            self.state.edit = None;
            return vec![];
        }
        if edit.text.trim().is_empty()
            && edit.added.is_empty()
            && !self.state.message(&edit.item).is_some_and(|message| {
                // A link's picture isn't a file of the message's own,
                // which Matrix doesn't tell apart; a sticker isn't either,
                // but stays when the text goes.
                let stickers = message
                    .attachments
                    .iter()
                    .filter(|file| file.placement == chat::Placement::Sticker)
                    .count();
                let files = match Network::of(&edit.room) {
                    Network::Discord => message.own_files + stickers,
                    Network::Matrix => message.attachments.len(),
                };
                files > edit.removed.len()
            })
        {
            return self.request_delete(edit.item);
        }
        let body = self.outgoing_body(&edit.room, &edit.text);
        if body.len() > chat::MAX_MESSAGE_BYTES {
            self.state.notice = Some("Keep messages under 16 KB.".into());
            return vec![];
        }
        // As a message sent, but one that was longer already, as one from
        // when the account had Nitro, may be made shorter: Discord decides.
        let long = body.trim().chars().count();
        if let Some(limit) = self.limit_for(&edit.room, &body)
            && long > limit.max(edit.original.trim().chars().count())
        {
            self.state.notice = Some(format!("Discord messages are at most {limit} characters."));
            return vec![];
        }
        if self.state.preview {
            self.update_sample(&edit.room, &edit.item, |message| {
                message.body.clone_from(&body);
                message.formatted = has_markdown(&body);
                message.edited = !edit.silent;
                message.edited_at = crate::clock::now_ms() / 1000;
                let own = message.own_files;
                let mut at = 0;
                message.attachments.retain(|_| {
                    at += 1;
                    !edit.removed.contains(&(at - 1))
                });
                message.own_files = own.saturating_sub(edit.removed.len());
                // The files added go after its own, as Discord lists them.
                let at = message.own_files;
                let added = edit.added.iter().map(|file| chat::Attachment {
                    name: file.name.clone(),
                    size: Some(file.size),
                    image: false,
                    dimensions: None,
                    preview: None,
                    preview_failed: false,
                    placeholder: None,
                    shown_size: None,
                    placement: chat::Placement::default(),
                    spoiler: file.spoiler,
                    video: false,
                    gif: None,
                    url: None,
                    description: (!file.description.is_empty()).then(|| file.description.clone()),
                    ..Default::default()
                });
                message.attachments.splice(at..at, added);
                message.own_files += edit.added.len();
            });
            self.state.edit = None;
            return vec![];
        }
        // Encrypted Messages: an edit in a chat that sends encrypted goes
        // encrypted too.
        let body = Self::sealed_body(&edit.room, body);
        self.state.notice = None;
        self.state.mention_query = None;
        if edit.silent {
            self.state.sending = Some(edit.room.clone());
            // What the old one answered, the new one answers, quietly.
            let reply = self
                .state
                .message(&edit.item)
                .and_then(|message| message.reply.as_ref())
                .and_then(|reply| reply.item.clone());
            // Discord's side deletes the old one once Discord took the new
            // one: sent together, a new one refused lost both.
            let replaces = edit
                .item
                .strip_prefix("d:")
                .and_then(|id| id.parse::<u64>().ok());
            self.silent_edit_sent = true;
            // It's sent beside the composer, whose draft, files and reply
            // its answer leaves alone.
            self.sent_draft = None;
            self.sent_reply = None;
            self.sent_parts = 1;
            self.sent_files.clear();
            let mut effects = vec![Effect::Backend(Command::Send {
                room: edit.room.clone(),
                body,
                options: chat::SendOptions {
                    quiet_reply: true,
                    silent: true,
                    replaces,
                    ..Default::default()
                },
                reply,
                files: edit.added.iter().map(outgoing_file).collect(),
            })];
            if replaces.is_none() {
                effects.push(Effect::Backend(Command::Delete {
                    room: edit.room,
                    item: edit.item,
                    scrub: false,
                }));
            }
            return effects;
        }
        let added = edit.added.iter().map(outgoing_file).collect();
        self.state.saving.push(super::Saving {
            edit: edit.clone(),
            joined: None,
        });
        vec![Effect::Backend(Command::Edit {
            room: edit.room,
            item: edit.item,
            body,
            removed: edit.removed,
            added,
        })]
    }

    /// Animated Messages, in Plugins: a message of this account's says
    /// `text` in place of what it said, as an edit that opens no field and
    /// holds no composer.
    pub(super) fn edit_body(&mut self, item: String, text: &str) -> Vec<Effect> {
        let (Some(room), Some(message)) = (
            self.state.room_of(&item).cloned(),
            self.state.message(&item),
        ) else {
            return vec![];
        };
        if !message.own
            || !message.can_edit
            || !self.state.can_write_in(&room)
            || text.trim().is_empty()
        {
            return vec![];
        }
        let body = self.outgoing_body(&room, text);
        if body.len() > chat::MAX_MESSAGE_BYTES {
            return vec![];
        }
        if self.state.preview {
            self.update_sample(&room, &item, |message| {
                message.body.clone_from(&body);
                message.formatted = has_markdown(&body);
                message.edited = true;
                message.edited_at = crate::clock::now_ms() / 1000;
            });
            return vec![];
        }
        let body = Self::sealed_body(&room, body);
        vec![Effect::Backend(Command::Edit {
            room,
            item,
            body,
            removed: Vec::new(),
            added: Vec::new(),
        })]
    }

    /// Add Attachments: files chosen while a Discord message of one's own is
    /// edited go with the edit, after the files it keeps, as many as a
    /// message carries and as large as the room takes; why any can't go
    /// is the notice.
    pub(super) fn add_edit_files(&mut self, paths: Vec<PathBuf>) -> Vec<Effect> {
        let Some(edit) = &self.state.edit else {
            return vec![];
        };
        let room = edit.room.clone();
        if Network::of(&room) != Network::Discord || paths.is_empty() {
            return vec![];
        }
        if self.disabled_in(&room).attachments {
            self.state.notice = Some(Disabled::ATTACHMENTS.into());
            return vec![];
        }
        let Some(limit) = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == room)
            .map(|listed| listed.upload_limit)
        else {
            return vec![];
        };
        let kept = self.state.message(&edit.item).map_or(0, |message| {
            message.own_files.saturating_sub(edit.removed.len())
        });
        let Some(edit) = &mut self.state.edit else {
            return vec![];
        };
        let mut problem = None;
        for path in paths {
            if kept + edit.added.len() >= chat::MAX_FILES {
                problem = Some(format!(
                    "A message carries up to {} files.",
                    chat::MAX_FILES
                ));
                break;
            }
            match chat::Staged::read(path, limit) {
                Ok(file) => edit.added.push(file),
                Err(error) => problem = problem.or(Some(error)),
            }
        }
        self.state.notice = problem;
        vec![]
    }

    /// Takes a file added to the edit off again, by its place among those
    /// added.
    pub(super) fn remove_edit_added(&mut self, at: usize) -> Vec<Effect> {
        if let Some(edit) = &mut self.state.edit
            && at < edit.added.len()
        {
            edit.added.remove(at);
        }
        vec![]
    }

    /// `body` as it goes out in a room: encrypted in a chat Encrypted
    /// Messages sends encrypted.
    #[cfg_attr(
        not(feature = "discord"),
        allow(unused_variables, reason = "only Discord's chats are encrypted here")
    )]
    pub(super) fn sealed_body(room: &str, body: String) -> String {
        #[cfg(feature = "discord")]
        if let Some(sealing) = crate::security::Sealing::of(room) {
            return sealing.seal(&body);
        }
        body
    }

    /// What a message carries on the wire for text as typed in a room: links
    /// without tracking, mentions and emoji written as Discord has them.
    /// Whatever is typed to be sent goes through here: a message, an edit, a
    /// forum post's first message, and what's added to a forward.
    /// With Fake Nitro, an emoji this account may not use goes as a link to its
    /// picture.
    pub(super) fn outgoing_body(&self, room: &str, text: &str) -> String {
        // Text Replace, in Extra Features: the text as its rules change it,
        // before anything else reads it.
        let replaced = crate::text_replace::apply(text);
        let text = &*replaced;
        // Invisible Characters, in Security: before anything else reads it.
        // A message hidden with Invisible Chat is made of them.
        #[cfg(feature = "discord")]
        let hid = crate::invisible_chat::hid(text);
        #[cfg(not(feature = "discord"))]
        let hid = false;
        let text = if crate::security::strip_invisible() && !hid {
            crate::security::without_invisible(text)
        } else {
            std::borrow::Cow::Borrowed(text)
        };
        let text = &*text;
        // OpSec Autocorrect, in Security: written the same tidy way.
        let text = if crate::security::opsec() {
            crate::opsec::corrected(text)
        } else {
            std::borrow::Cow::Borrowed(text)
        };
        let text = &*text;
        // Without tracking, and with Embedded URLs, in Plugins, posts' links
        // to the sites that embed them.
        let text = crate::links::sent(
            text,
            self.state.strip_tracking,
            crate::extras::embedded_urls(),
        );
        if self.state.preview {
            return text.into_owned();
        }
        // The people mentions are wired to are those of the room on
        // screen: a room elsewhere, written to from a notification, has
        // its names left as typed rather than wired to someone else.
        let wired = if self.state.shows_room(room) && text.contains(['@', '#']) {
            mention::wire(&text, &self.state.mention_candidates())
        } else {
            text.into_owned()
        };
        if Network::of(room) == Network::Discord {
            let fake = crate::extras::fake_nitro();
            // An emoji is written with colons, by its name or its tag.
            let sets = if wired.contains(':') {
                self.emoji_sets_in(Some(room), false)
            } else {
                Vec::new()
            };
            let (usable, locked): (Vec<chat::CustomEmoji>, Vec<chat::CustomEmoji>) = sets
                .into_iter()
                .flat_map(|set| set.emoji)
                .partition(|emoji| emoji.usable);
            let wired = chat::wire_emoji(&wired, &usable);
            // Discord's "Automatically convert emoticons in your messages
            // to emoji", from the account's settings.
            let wired = if self.converts_emoticons() {
                crate::emoticons::convert(&wired).into_owned()
            } else {
                wired
            };
            let wired = if fake.on {
                crate::fake_nitro::wire(&wired, &locked, fake)
            } else {
                wired
            };
            // As Discord keeps it, so what shows while it goes is what comes
            // back.
            crate::emoji::unicode(&wired).trim().to_owned()
        } else {
            // A Discord emoji picked into the field, elsewhere by its name.
            chat::named_emoji(&wired).0
        }
    }

    /// Message Preview: `text` as it'll show once sent in a room, going out
    /// and coming back as a message does.
    pub fn preview_text(&self, room: &str, text: &str) -> chat::Topic {
        let silent = text
            .strip_prefix("@silent")
            .filter(|rest| rest.starts_with(char::is_whitespace))
            .filter(|_| Network::of(room) == Network::Discord);
        let body = self.outgoing_body(room, silent.unwrap_or(text));
        if Network::of(room) != Network::Discord {
            return chat::Topic {
                body,
                ..chat::Topic::default()
            };
        }
        let guild = discord::parse_room(room).map(|(guild, _)| guild);
        self.shown_text(guild, &crate::fake_nitro::shown_text(&body))
    }

    /// Whether the Discord account's settings convert emoticons to emoji,
    /// as they do unless turned off.
    fn converts_emoticons(&self) -> bool {
        #[cfg(feature = "discord")]
        return self
            .discord
            .as_ref()
            .and_then(|snapshot| snapshot.account.as_ref())
            .is_none_or(|account| account.convert_emoticons);
        #[cfg(not(feature = "discord"))]
        true
    }

    pub(super) fn unstage(&mut self, index: usize) -> Vec<Effect> {
        match self.state.selected.clone() {
            Some(id) => self.unstage_in(id, index),
            None => vec![],
        }
    }

    /// Takes the file at `index` out of a room's next message.
    pub(super) fn unstage_in(&mut self, room: String, index: usize) -> Vec<Effect> {
        if let Some(staged) = self.state.staged.get_mut(&room)
            && index < staged.len()
        {
            staged.remove(index);
        }
        vec![]
    }

    pub(super) fn toggle_spoiler(&mut self, index: usize) -> Vec<Effect> {
        match self.state.selected.clone() {
            Some(id) => self.toggle_spoiler_in(id, index),
            None => vec![],
        }
    }

    /// Marks the file at `index` of a room's next message as a spoiler, or
    /// not, where the room has them.
    pub(super) fn toggle_spoiler_in(&mut self, room: String, index: usize) -> Vec<Effect> {
        let spoilers = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == room)
            .is_some_and(|listed| listed.capabilities.spoilers);
        if spoilers
            && let Some(file) = self
                .state
                .staged
                .get_mut(&room)
                .and_then(|staged| staged.get_mut(index))
        {
            file.spoiler = !file.spoiler;
        }
        vec![]
    }

    /// Encrypted Archives: the file of packing `job` replaced by its ZIP (or,
    /// for Modify Attachment's size and format, by the picture made of it),
    /// unless it was taken out meanwhile. One larger than the room takes, or
    /// that couldn't be made, leaves the file as it was, saying why.
    pub(super) fn staged_zipped(&mut self, job: u64, made: Result<PathBuf, String>) {
        let Some((room, file)) = self.state.staged.iter_mut().find_map(|(room, staged)| {
            staged
                .iter_mut()
                .find(|file| file.packing == Some(job))
                .map(|file| (room, file))
        }) else {
            return;
        };
        file.packing = None;
        let limit = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == *room)
            .map_or(u64::MAX, |listed| listed.upload_limit);
        match made.and_then(|archive| chat::Staged::read(archive, limit)) {
            Ok(archive) => {
                // A picture written again (Size and Format) is still what
                // was described; a ZIP isn't.
                let description = if archive.image {
                    std::mem::take(&mut file.description)
                } else {
                    String::new()
                };
                *file = chat::Staged {
                    spoiler: file.spoiler,
                    number: file.number,
                    description,
                    ..archive
                };
            }
            Err(why) => self.state.notice = Some(why),
        }
    }

    /// Modify Attachment's Save: the file at `index` of a room's next
    /// message goes under `name` (its own when left empty; no folders),
    /// with `description` as its alt text, and as a spoiler where the room
    /// has them.
    pub(super) fn modify_staged_in(
        &mut self,
        room: String,
        index: usize,
        name: &str,
        description: String,
        spoiler: bool,
    ) -> Vec<Effect> {
        let spoilers = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == room)
            .is_some_and(|listed| listed.capabilities.spoilers);
        let Some(file) = self
            .state
            .staged
            .get_mut(&room)
            .and_then(|staged| staged.get_mut(index))
        else {
            return vec![];
        };
        let name = name.trim().replace(['/', '\\'], "_");
        if !name.is_empty() {
            file.name = name;
        }
        description.trim().clone_into(&mut file.description);
        if spoilers {
            file.spoiler = spoiler;
        }
        vec![]
    }

    pub(super) fn send(&mut self) -> Vec<Effect> {
        match self.state.selected.clone() {
            Some(room) => self.send_from(room),
            None => vec![],
        }
    }

    /// Enter in the composer of a room on screen, the selected one or the
    /// one beside: its command runs, or its message goes.
    pub(super) fn send_from(&mut self, room: String) -> Vec<Effect> {
        if self.writes_command_in(&room) {
            return self.run_written_command(&room);
        }
        // Until the room's commands come, `/` and what follows may be one
        // of them: it isn't sent as a message.
        if self.state.slash_query_in(&room).is_some() {
            if self.state.app_commands.loading(&room) {
                return vec![];
            }
            // Nor with a list that went and isn't on its way: it's asked
            // for. Offline nothing can be, and the text goes as ever.
            if self.state.app_commands.unknown(&room)
                && let Some(ask) = self.ask_commands_in(&room)
            {
                return vec![ask];
            }
        }
        self.send_in(room)
    }

    /// Sends `text` in a room as its composer would, leaving what the
    /// composer holds as it was.
    pub(super) fn send_text_in(&mut self, room: String, text: String) -> Vec<Effect> {
        self.send_beside_composer(room, text, None, false)
    }

    /// Sends `text` written outside the window, a reply from a
    /// notification or an agent's message: from the room's composer when
    /// the room is on screen, else straight to Discord, made as the
    /// composer makes a message. [`AppState::send_refusal`] said it can go.
    pub(super) fn send_reply_in(&mut self, room: String, text: String) -> Vec<Effect> {
        let unopened = !self.state.can_write_in(&room);
        self.send_beside_composer(room, text, None, unopened)
    }

    /// A reply from a notification that couldn't go: the window says why,
    /// and so does a notification, as one that failed to send does, since
    /// the window may be hidden.
    pub(super) fn reply_not_sent(&mut self, room: String, text: &str, why: &str) -> Vec<Effect> {
        self.state.notice = Some(why.to_owned());
        if self.state.do_not_disturb() {
            return vec![];
        }
        vec![Effect::Notify(chat::Alert {
            room,
            title: "Your message failed to send!".into(),
            body: chat::notification_text(text),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(chat::OwnNotice::Unsent),
            english_body: false,
        })]
    }

    /// [`Action::SendSlash`].
    pub(super) fn send_slash(&mut self, text: String, reply: Option<String>) -> Vec<Effect> {
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        let compose = self.state.compose.remove(&room);
        let staged = self.state.staged.remove(&room);
        if let Some(item) = reply {
            self.reply(item);
        }
        let mut effects = self.set_draft(text);
        effects.extend(self.send());
        self.sent_reply = None;
        self.state.compose.remove(&room);
        if let Some(compose) = compose {
            self.state.compose.insert(room.clone(), compose);
        }
        if let Some(staged) = staged {
            self.state.staged.insert(room, staged);
        }
        effects
    }

    /// Sends `text` in a room, as a reply to `reply` when given, leaving
    /// what the composer holds as it was: its draft, its files, and its
    /// reply, which the message sent doesn't let go of either. With
    /// `unopened`, the room isn't on screen and its composer isn't asked
    /// whether it can send.
    pub(super) fn send_beside_composer(
        &mut self,
        room: String,
        text: String,
        reply: Option<String>,
        unopened: bool,
    ) -> Vec<Effect> {
        let draft = self.state.drafts.insert(room.clone(), text);
        let compose = self.state.compose.remove(&room);
        let staged = self.state.staged.remove(&room);
        if let Some(item) = reply {
            self.reply(item);
        }
        let mut effects = if unopened {
            self.send_made(room.clone())
        } else {
            self.send_in(room.clone())
        };
        self.sent_reply = None;
        self.state.compose.remove(&room);
        match draft {
            Some(draft) => {
                // The draft back in place stays saved: Message Burst let go
                // of the text sent, not of it.
                effects
                    .retain(|effect| !matches!(effect, Effect::Backend(Command::SaveDraft { .. })));
                self.state.drafts.insert(room.clone(), draft)
            }
            None => self.state.drafts.remove(&room),
        };
        if let Some(compose) = compose {
            self.state.compose.insert(room.clone(), compose);
        }
        if let Some(staged) = staged {
            self.state.staged.insert(room, staged);
        }
        effects
    }

    /// Sends what the composer of a room on screen holds: the selected
    /// room's, or the thread's beside it.
    pub(super) fn send_in(&mut self, id: String) -> Vec<Effect> {
        if !self.state.can_send_in(&id) {
            return vec![];
        }
        let mut effects = self.send_made(id.clone());
        // Sending reads the channel, one marked unread too.
        if !effects.is_empty() {
            self.held_unread.take_if(|held| *held == id);
        }
        self.guide_talked(&id, &mut effects);
        effects
    }

    /// Sends what the composer of a room holds, as the message it makes:
    /// the room's on screen, or a Discord room that isn't, written outside
    /// the window. Asking whether it can send is the caller's.
    fn send_made(&mut self, id: String) -> Vec<Effect> {
        let draft = self.state.drafts.get(&id).cloned().unwrap_or_default();
        let compose = self.state.compose.get(&id).cloned();
        // Discord's `@silent` at the start sends a message that notifies
        // nobody; Matrix has no such thing. An edit can't change it.
        let silent_text = draft
            .strip_prefix("@silent")
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
            .filter(|_| Network::of(&id) == Network::Discord);
        // Silent Message Toggle, in Extra Features: lit, what's sent notifies
        // nobody, as `@silent` does.
        let silent = silent_text.is_some()
            || (self.state.silent_send && Network::of(&id) == Network::Discord);
        let text = silent_text.map_or(draft.as_str(), str::trim_start);
        // Plus Reacts and Sed Edit, in Plugins: they act on a message
        // already there rather than sending one.
        if let Some(effects) = self.compose_plus_act(&id, text) {
            return effects;
        }
        // Discord's built-in commands written out: the message one makes,
        // or a nickname changed.
        let made;
        let mut tts = false;
        let text = match self.built_in_send(&id, text) {
            None => text,
            Some(super::slash::BuiltInSend::Nothing) => return vec![],
            Some(super::slash::BuiltInSend::Nick(nick)) => return self.built_in_nick(&id, nick),
            Some(super::slash::BuiltInSend::Message { text, tts: aloud }) => {
                tts = aloud;
                made = text;
                made.as_str()
            }
        };
        // Custom Commands and More Commands, in Plugins: the text they make.
        // One with blanks goes once they're filled.
        let expanded;
        let saved = self.saved_reply(&id, text);
        if let Some(why) = saved.as_ref().and_then(|filled| filled.refusal()) {
            self.state.notice = Some(why);
            return vec![];
        }
        let made = saved.map(|filled| filled.text);
        let text = match made.or_else(|| crate::compose_plus::command(text)) {
            Some(made) => {
                expanded = made;
                expanded.as_str()
            }
            None => text,
        };
        // Where it's to be cut in parts, marked in it from here on: what
        // follows changes the text.
        let cut = self.with_chosen_cuts(&id, text);
        let text = cut.as_deref().unwrap_or(text);
        // Word Guard, in Plugins: the words it watches for starred out, or
        // nothing sent.
        let guarded;
        let text = match crate::compose_plus::guard(text) {
            crate::compose_plus::Guard::Pass => text,
            crate::compose_plus::Guard::Censored(changed) => {
                guarded = changed;
                guarded.as_str()
            }
            crate::compose_plus::Guard::Blocked(_) => {
                self.state.notice = Some("Not sent: it has a word Word Guard blocks.".into());
                return vec![];
            }
        };
        // Auto Vaporwave and Signature, in Plugins.
        let dressed = crate::compose_plus::dress(text);
        let text = dressed.as_str();
        let body = self.outgoing_body(&id, text);
        let (body, cuts) = match &cut {
            Some(_) => crate::split::unmarked(&body),
            None => (body, Vec::new()),
        };
        // `@silent` alone, or a text its rules left nothing of, is no
        // message without files: Discord refuses an empty one.
        if body.trim().is_empty() && self.state.staged.get(&id).is_none_or(Vec::is_empty) {
            return vec![];
        }
        if body.len() > chat::MAX_MESSAGE_BYTES {
            self.state.notice = Some("Keep messages under 16 KB.".into());
            return vec![];
        }
        // Encrypted Archives: the file would go in the clear.
        if self.state.packs_in(&id) {
            self.state.notice = Some(PACKING.into());
            return vec![];
        }
        // Undo Send may put files back beside those added since.
        if self
            .state
            .staged
            .get(&id)
            .is_some_and(|staged| staged.len() > chat::MAX_FILES)
        {
            self.state.notice = Some(format!(
                "A message carries up to {} files.",
                chat::MAX_FILES
            ));
            return vec![];
        }
        // Message Burst, in Plugins: soon after your last message, this one
        // joins it, which is edited, rather than going on its own.
        if !silent
            && !tts
            && compose.is_none()
            // One cut by hand goes in its own parts.
            && cuts.is_empty()
            && let Some(effects) = self.burst(&id, text)
        {
            return effects;
        }
        if self.state.preview {
            let item = uuid::Uuid::new_v4().to_string();
            let messages = self.samples.entry(id.clone()).or_default();
            messages.push(Arc::new(ChatMessage {
                id: item.clone(),
                item,
                author: "You".into(),
                sender: "You".into(),
                formatted: has_markdown(&body),
                body,
                time: "Local preview".into(),
                own: true,
                reply: match compose {
                    Some(Compose::Reply {
                        item,
                        author,
                        body,
                        emoji,
                        ..
                    }) => Some(Reply {
                        author,
                        avatar: self
                            .state
                            .message(&item)
                            .and_then(|original| original.avatar.clone()),
                        color: self
                            .state
                            .message(&item)
                            .and_then(|original| original.color),
                        tag: self
                            .state
                            .message(&item)
                            .and_then(|original| original.tag.clone()),
                        body,
                        emoji,
                        item: Some(item),
                    }),
                    _ => None,
                },
                ..sample_actions()
            }));
            self.state.messages = Arc::new(messages.clone());
            self.state.drafts.remove(&id);
            self.state.compose.remove(&id);
            return vec![];
        }
        // Encrypted Messages: in a chat that sends encrypted, each part
        // goes encrypted, so each holds less text.
        #[cfg(feature = "discord")]
        let sealing = crate::security::Sealing::of(&id);
        let limit = self.limit_for(&id, &body);
        // Discord takes 2,000 characters, 4,000 with Nitro: a longer
        // message goes in parts with Split Long Messages, else not at all.
        let parts = match limit {
            Some(limit) if !cuts.is_empty() => crate::split::split_chosen(&body, &cuts, limit),
            Some(limit) if body.chars().count() > limit => {
                if !crate::extras::split_long() {
                    self.state.notice = Some(format!(
                        "Discord messages are at most {limit} characters. Turn on Split Long Messages to send it in parts."
                    ));
                    return vec![];
                }
                crate::split::split_message(&body, limit)
            }
            _ => vec![body],
        };
        #[cfg(feature = "discord")]
        let parts = match &sealing {
            Some(sealing) => parts.iter().map(|part| sealing.seal(part)).collect(),
            None => parts,
        };
        self.state.sending = Some(id.clone());
        self.state.notice = None;
        // The mentions offered are the composer's on screen.
        if self.state.shows_room(&id) {
            self.state.mention_query = None;
        }
        self.sent_draft = Some(draft);
        self.sent_parts = parts.len();
        let files: Vec<chat::OutgoingFile> = self
            .state
            .staged
            .get(&id)
            .into_iter()
            .flatten()
            .map(outgoing_file)
            .collect();
        self.sent_files = files.iter().map(|file| file.path.clone()).collect();
        // A message goes after the newest, which show again for it.
        let mut effects = if self.state.selected.as_ref() == Some(&id) {
            self.jump_to_present()
        } else {
            vec![]
        };
        // The reply goes with the first part, the files with the last.
        let quiet_reply = matches!(compose, Some(Compose::Reply { ping: false, .. }));
        let mut reply = match compose {
            Some(Compose::Reply { item, .. }) => Some(item),
            _ => None,
        };
        // The reply leaves the composer as the message goes.
        self.sent_reply = match reply {
            Some(_) => self
                .state
                .compose
                .remove(&id)
                .map(|compose| (id.clone(), compose)),
            None => None,
        };
        let mut files = Some(files);
        let last = parts.len().saturating_sub(1);
        for (at, body) in parts.into_iter().enumerate() {
            effects.push(Effect::Backend(Command::Send {
                room: id.clone(),
                body,
                options: chat::SendOptions {
                    quiet_reply,
                    silent,
                    tts,
                    not_before: self.send_hold,
                    ..Default::default()
                },
                reply: reply.take(),
                files: if at == last {
                    files.take().unwrap_or_default()
                } else {
                    Vec::new()
                },
            }));
        }
        self.burst_from = Some((id, std::time::Instant::now()));
        effects
    }

    /// Where the person chose `text`, written in `room`, is cut; none once
    /// it changed.
    pub fn chosen_cuts(&self, room: &str, text: &str) -> Option<&[usize]> {
        let (of, chosen, cuts) = self.chosen_cuts.as_ref()?;
        (of == room && chosen == text).then_some(cuts.as_slice())
    }

    /// `text`, what a message of `room` says, with the cuts chosen for it
    /// marked: none were, it changed since, or Split Long Messages is off.
    /// It's all that was written, or all after an `@silent`.
    fn with_chosen_cuts(&self, room: &str, text: &str) -> Option<String> {
        let (of, chosen, cuts) = self.chosen_cuts.as_ref()?;
        if of != room || cuts.is_empty() || text.is_empty() || !crate::extras::split_long() {
            return None;
        }
        let before = chosen.strip_suffix(text)?;
        if !matches!(before.trim_end(), "" | "@silent") {
            return None;
        }
        let cuts: Vec<usize> = cuts
            .iter()
            .filter_map(|cut| cut.checked_sub(before.len()))
            .collect();
        Some(crate::split::marked(text, &cuts))
    }

    /// The draft of `room` let go, as a message sent lets it go.
    fn let_go_of_draft(&mut self, room: &str) -> Vec<Effect> {
        self.state.drafts.remove(room);
        if self.state.preview {
            return vec![];
        }
        vec![
            Effect::Backend(Command::Typing {
                room: room.to_owned(),
                typing: false,
            }),
            Effect::Backend(Command::SaveDraft {
                room: room.to_owned(),
                body: String::new(),
            }),
        ]
    }

    /// Plus Reacts and Sed Edit on `text`, the draft of `room` on Enter:
    /// what they do, or `None` when neither is on or it isn't theirs.
    fn compose_plus_act(&mut self, room: &str, text: &str) -> Option<Vec<Effect>> {
        let (plus, sed) = crate::compose_plus::with(|config| (config.plus_reacts, config.sed));
        if self.state.selected.as_deref() != Some(room)
            || self
                .state
                .staged
                .get(room)
                .is_some_and(|staged| !staged.is_empty())
        {
            return None;
        }
        if plus && let Some((up, emoji)) = crate::compose_plus::plus_react(text) {
            let item = self
                .state
                .messages
                .iter()
                .rev()
                .filter(|message| !message.deleted)
                .nth(up - 1)
                .map(|message| message.item.clone());
            let key = if emoji.chars().any(char::is_alphanumeric) {
                let sets = self.emoji_sets_as(false);
                let custom: HashMap<&str, &chat::CustomEmoji> = sets
                    .iter()
                    .flat_map(|set| &set.emoji)
                    .map(|emoji| (emoji.text.trim_matches(':'), emoji))
                    .collect();
                crate::emoji::discord_key(&emoji, &custom)
                    .filter(|(_, usable)| *usable)
                    .map(|(key, _)| key)
            } else {
                Some(emoji)
            };
            let (Some(item), Some(key)) = (item, key) else {
                self.state.notice = Some("Plus Reacts: no such emoji or message.".into());
                return Some(vec![]);
            };
            let mut effects = self.react(item, key);
            effects.extend(self.let_go_of_draft(room));
            return Some(effects);
        }
        if sed && let Some(sed) = crate::compose_plus::Sed::parse(text) {
            let Some(item) = self.state.last_own_editable() else {
                self.state.notice = Some("Sed Edit: you have no message here to edit.".into());
                return Some(vec![]);
            };
            // An edit open is the text written in it, which this would replace.
            if self.state.edit.is_some() {
                self.state.notice = Some("Sed Edit: save or cancel the edit open first.".into());
                return Some(vec![]);
            }
            self.begin_edit(item);
            let changed = self
                .state
                .edit
                .as_ref()
                .and_then(|edit| sed.apply(&edit.text));
            let Some(changed) = changed else {
                self.state.edit = None;
                self.state.notice = Some("Sed Edit: nothing matched in your last message.".into());
                return Some(vec![]);
            };
            if let Some(edit) = &mut self.state.edit {
                edit.text = changed;
            }
            let mut effects = self.save_edit();
            // Refused, the notice says why and the composer keeps it.
            if self.joined(text) {
                effects.extend(self.let_go_of_draft(room));
            }
            return Some(effects);
        }
        None
    }

    /// Message Burst: `text`, sent in `room` within the seconds chosen of
    /// this account's last message there, which is still the newest, is
    /// added under it by an edit. `None` when it goes as it is.
    fn burst(&mut self, room: &str, text: &str) -> Option<Vec<Effect>> {
        let secs = crate::compose_plus::with(|config| config.burst_secs);
        let recent = self.burst_from.as_ref().is_some_and(|(last, when)| {
            last == room && when.elapsed() < std::time::Duration::from_secs(secs)
        });
        // An edit open keeps what's written in it: the message goes on its own.
        if secs == 0
            || !recent
            || self.state.edit.is_some()
            || self.state.preview
            // The newest isn't loaded: the last here is an old one.
            || self.state.detached
            || self.state.selected.as_deref() != Some(room)
            || self
                .state
                .staged
                .get(room)
                .is_some_and(|staged| !staged.is_empty())
            || Network::of(room) != Network::Discord
        {
            return None;
        }
        let last = self
            .state
            .messages
            .iter()
            .rev()
            .find(|message| !message.deleted)?;
        // An edit of it on its way holds back another: the message goes on
        // its own.
        if !last.own || !last.can_edit || self.state.saves(&last.item) {
            return None;
        }
        let item = last.item.clone();
        self.begin_edit(item);
        let limit = self.message_limit(room).unwrap_or(usize::MAX);
        let edit = self.state.edit.as_mut()?;
        let joined = format!("{}\n{text}", edit.text);
        if joined.chars().count() > limit {
            self.state.edit = None;
            return None;
        }
        edit.text = joined;
        let mut effects = self.save_edit();
        if !self.joined(text) {
            // Too long with its mentions and emoji written out, say: it goes
            // on its own.
            self.state.notice = None;
            return None;
        }
        effects.extend(self.let_go_of_draft(room));
        self.burst_from = Some((room.to_owned(), std::time::Instant::now()));
        Some(effects)
    }

    /// After [`Self::save_edit`] of what the composer's `text` made of a
    /// message: whether it went. Its edit closes, as no field shows it, and
    /// `text` is kept until Discord took it.
    fn joined(&mut self, text: &str) -> bool {
        // The preview's is done with.
        let Some(edit) = self.state.edit.take() else {
            return true;
        };
        // Silent Edit's goes as a message, and closes with its answer.
        if edit.silent && self.state.sending.is_some() {
            self.state.edit = Some(edit);
            return true;
        }
        let mut saving = self.state.saving.iter_mut();
        let Some(saving) = saving.find(|saving| saving.edit == edit) else {
            return false;
        };
        saving.joined = Some(text.to_owned());
        true
    }

    /// Discord refused an edit, or it never went: what was written in the
    /// composer goes back there, before what's written there since. It was
    /// lost.
    pub(super) fn edit_refused(&mut self, sent: Option<super::Saving>) -> Vec<Effect> {
        let Some((room, text)) = sent.and_then(|sent| Some((sent.edit.room, sent.joined?))) else {
            return vec![];
        };
        self.leave_command(&room);
        let draft = self.state.drafts.entry(room.clone()).or_default();
        *draft = if draft.trim().is_empty() {
            text
        } else {
            format!("{text}\n{draft}")
        };
        let body = draft.clone();
        vec![Effect::Backend(Command::SaveDraft { room, body })]
    }

    /// Repeat Message, in Plugins: a message's text sent again in its
    /// conversation, with `reply` as a reply to it; the composer keeps
    /// what it holds.
    pub(super) fn repeat_message(&mut self, item: String, reply: bool) -> Vec<Effect> {
        let (Some(room), Some(message)) = (
            self.state.room_of(&item).cloned(),
            self.state.message(&item),
        ) else {
            return vec![];
        };
        let text = self.state.as_typed(message);
        if text.trim().is_empty() || !self.state.can_write_in(&room) {
            return vec![];
        }
        self.send_beside_composer(room, text, reply.then_some(item), false)
    }

    /// Sends a voice message in `room`, where this account may: its
    /// recording alone, as a reply when the composer holds one, which it
    /// then leaves. What's written stays.
    pub(super) fn send_voice_message(
        &mut self,
        room: String,
        path: std::path::PathBuf,
        clip: chat::VoiceClip,
    ) -> Vec<Effect> {
        // One message at a time, as the composer sends: a voice message's
        // answer used to take a text's still going, its draft and files
        // kept for its answer, so the text's draft stayed after it went.
        if self.state.preview || self.state.voice_message_refusal(&room).is_some() {
            return vec![];
        }
        let reply = match self.state.compose.get(&room) {
            Some(Compose::Reply { item, ping, .. }) => Some((item.clone(), *ping)),
            _ => None,
        };
        if reply.is_some() {
            self.state.compose.remove(&room);
        }
        let mut effects = self.stop_recording();
        if self.state.selected.as_ref() == Some(&room) {
            effects.extend(self.jump_to_present());
        }
        // It's the message being sent until its answer comes, with no
        // draft or files of the composer's for that answer to clear.
        self.state.sending = Some(room.clone());
        self.sent_draft = None;
        self.sent_reply = None;
        self.sent_parts = 1;
        self.sent_files.clear();
        effects.push(Effect::Backend(Command::Send {
            room,
            body: String::new(),
            options: chat::SendOptions {
                quiet_reply: reply.as_ref().is_some_and(|(_, ping)| !ping),
                ..Default::default()
            },
            reply: reply.map(|(item, _)| item),
            files: vec![chat::OutgoingFile {
                path,
                spoiler: false,
                name: None,
                description: None,
                voice: Some(clip),
            }],
        }));
        effects
    }

    /// How many characters of `body` a message in `room` holds: fewer than
    /// [`Self::message_limit`] where it goes encrypted.
    pub fn limit_for(&self, room: &str, body: &str) -> Option<usize> {
        let limit = self.message_limit(room)?;
        #[cfg(feature = "discord")]
        if crate::security::Sealing::of(room).is_some() {
            return Some(crate::security::Sealing::limit(body, limit));
        }
        #[cfg(not(feature = "discord"))]
        let _ = body;
        Some(limit)
    }

    /// How many characters a message in `room` may have: Discord's 2,000,
    /// or 4,000 with Nitro (not Nitro Basic); none for Matrix, whose limit
    /// is in bytes.
    pub fn message_limit(&self, room: &str) -> Option<usize> {
        if Network::of(room) != Network::Discord {
            return None;
        }
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord
            && snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type == 2)
        {
            return Some(crate::discord_text::MAX_CHARS_NITRO);
        }
        #[cfg(feature = "discord")]
        {
            Some(crate::discord_text::MAX_CHARS)
        }
        #[cfg(not(feature = "discord"))]
        None
    }

    /// Adds files to the selected room's next message, saying why any can't go.
    pub(super) fn stage(&mut self, paths: Vec<PathBuf>) {
        // Checked here rather than with can_attach, which a full message also
        // turns off, so a paste that can't be added says why.
        if !self.state.can_write() || self.state.preview || paths.is_empty() {
            return;
        }
        // A forum's files go with a post, whose form they open, as Discord's
        // client opens it for files dropped on a forum.
        if self.state.forum().is_some() {
            if self.state.new_post().is_some_and(|post| post.posting) {
                return;
            }
            self.open_new_post();
            if self.state.new_post().is_none() {
                return;
            }
        }
        if let Some(id) = self.state.selected.clone() {
            self.stage_in(id, paths);
        }
    }

    /// Adds files to `room`'s next message, where they were chosen, though
    /// another room may show by now: a notice then says where they wait.
    pub(super) fn stage_for(&mut self, room: String, paths: Vec<PathBuf>) {
        if self.state.selected.as_deref() == Some(room.as_str()) {
            self.stage(paths);
            return;
        }
        // The thread beside is on screen too.
        if self
            .state
            .aside
            .as_ref()
            .is_some_and(|aside| aside.room == room)
        {
            self.stage_aside(paths);
            return;
        }
        if self.state.preview || paths.is_empty() {
            return;
        }
        let Some(name) = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == room && self.state.writable(listed))
            .map(|listed| listed.name.clone())
        else {
            return;
        };
        self.stage_in(room, paths);
        if self.state.notice.is_none() {
            self.state.notice = Some(format!(
                "Your files are ready in {name}, for its next message."
            ));
        }
    }

    /// Adds files to the thread beside's next message, saying why any can't go.
    pub(super) fn stage_aside(&mut self, paths: Vec<PathBuf>) {
        let Some(id) = self.state.aside.as_ref().map(|aside| aside.room.clone()) else {
            return;
        };
        if !self.state.can_write_in(&id) || self.state.preview || paths.is_empty() {
            return;
        }
        self.stage_in(id, paths);
    }

    /// Adds files to a room's next message, up to as many and as large as
    /// it takes, saying why any can't go.
    fn stage_in(&mut self, id: String, paths: Vec<PathBuf>) {
        if self.disabled_in(&id).attachments {
            self.state.notice = Some(Disabled::ATTACHMENTS.into());
            return;
        }
        let Some(limit) = self
            .state
            .rooms
            .iter()
            .find(|room| room.id == id)
            .map(|room| room.upload_limit)
        else {
            return;
        };
        let staged = self.state.staged.entry(id).or_default();
        let mut problem = None;
        for path in paths {
            if staged.len() >= chat::MAX_FILES {
                problem = Some(format!(
                    "A message carries up to {} files.",
                    chat::MAX_FILES
                ));
                break;
            }
            match chat::Staged::read(path, limit) {
                Ok(file) => staged.push(file),
                Err(error) => problem = problem.or(Some(error)),
            }
        }
        self.state.notice = problem;
    }

    /// Leave reply mode.
    pub(super) fn finish_compose(&mut self, room: &str) {
        self.state.compose.remove(room);
    }
}

/// Why a message waits while Encrypted Archives packs one of its files.
pub(super) const PACKING: &str =
    "Not sent yet: a file is still being encrypted. Send it again once it's ready.";

impl AppState {
    /// Whether an edit of `item` waits for Discord's answer.
    pub fn saves(&self, item: &str) -> bool {
        self.saving.iter().any(|saving| saving.edit.item == item)
    }

    /// Whether a message or an edit is on its way, which signing out waits
    /// for.
    pub fn on_its_way(&self) -> bool {
        self.sending.is_some() || !self.saving.is_empty()
    }

    /// The edit of `item` was answered, or never went.
    pub(super) fn edit_answered(&mut self, room: &str, item: &str) -> Option<super::Saving> {
        let mut saving = self.saving.iter();
        let at = saving.position(|saving| saving.edit.room == room && saving.edit.item == item)?;
        Some(self.saving.remove(at))
    }

    /// Discord took the edit as `sent`: its field closes, unless it was
    /// written in since, which is there to be saved too.
    pub(super) fn edit_saved(&mut self, sent: Editing) {
        let same = |edit: &&mut Editing| edit.room == sent.room && edit.item == sent.item;
        let Some(edit) = self.edit.as_mut().filter(same) else {
            return;
        };
        if edit.text == sent.text && edit.removed == sent.removed && edit.added == sent.added {
            self.edit = None;
            return;
        }
        edit.original = sent.text;
        // Their places were among the files it had.
        edit.removed.clear();
        edit.own_files = sent.own_files.saturating_sub(sent.removed.len()) + sent.added.len();
        edit.added.retain(|file| !sent.added.contains(file));
    }

    /// Whether a file waiting in `room` is being packed in an encrypted ZIP.
    pub(super) fn packs_in(&self, room: &str) -> bool {
        self.staged
            .get(room)
            .is_some_and(|staged| staged.iter().any(|file| file.packing.is_some()))
    }

    /// This account's newest message here it may still edit, which Up in
    /// an empty composer and Sed Edit change.
    fn last_own_editable(&self) -> Option<String> {
        self.messages
            .iter()
            .rev()
            .find(|message| message.own && message.can_edit && !message.deleted)
            .map(|message| message.item.clone())
    }

    /// A message's text as the composer has it written: its mentions by
    /// name, and its own custom emoji in Discord's form, which the field
    /// shows as their pictures and which names the very ones it had.
    fn as_typed(&self, message: &ChatMessage) -> String {
        let discord = discord::sender_user(&message.sender).is_some();
        let candidates = if discord && !message.mentions.is_empty() {
            self.mention_candidates()
        } else {
            Vec::new()
        };
        let body = mention::as_typed(&message.body, &message.mentions, |name, tag| {
            !discord || mention::wire(name, &candidates) == tag
        });
        let mut text = String::with_capacity(body.len());
        let mut at = 0;
        while let Some(next) = body[at..].chars().next() {
            // Code, addresses and what a tag was kept from being stay.
            let kept = crate::links::as_written(&body, at)
                .or_else(|| crate::emoji::tag_length(&body[at..]).map(|length| at + length));
            if let Some(end) = kept {
                text.push_str(&body[at..end]);
                at = end;
            } else if next == ':'
                && let Some(emoji) = message
                    .emoji
                    .iter()
                    .find(|emoji| !emoji.text.is_empty() && body[at..].starts_with(&emoji.text))
            {
                text.push_str(&crate::emoji::tag(emoji));
                at += emoji.text.len();
            } else {
                text.push(next);
                at += next.len_utf8();
            }
        }
        text
    }
}

/// A file waiting to go, as the network is handed it.
fn outgoing_file(file: &chat::Staged) -> chat::OutgoingFile {
    chat::OutgoingFile {
        path: file.path.clone(),
        spoiler: file.spoiler,
        name: file.renamed().map(str::to_owned),
        description: (!file.description.is_empty()).then(|| file.description.clone()),
        voice: None,
    }
}

/// Preview messages render as Markdown when they contain its punctuation.
pub(super) fn has_markdown(body: &str) -> bool {
    body.contains(['*', '_', '`', '~', '['])
}
