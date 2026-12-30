//! What's open about something that goes: a dialog about a server left or a
//! channel deleted, the thread beside once it's deleted or this account is
//! removed from it, and what's asked or written about a message deleted
//! meanwhile. Each closes as its subject goes, rather than stay on screen
//! with nothing behind it.

use super::*;

/// Whether `item`, listed in `before`, was deleted by the time of `now`, the
/// same conversation's next list: marked so by the message logger, or gone
/// from among messages still there. A list that only moved to another window
/// of the history, or dropped its oldest, deletes nothing.
pub fn deleted_since(before: &[Arc<ChatMessage>], now: &[Arc<ChatMessage>], item: &str) -> bool {
    let Some(was) = before.iter().find(|message| message.item == item) else {
        return false;
    };
    if was.deleted {
        return false;
    }
    if let Some(is) = now.iter().find(|message| message.item == item) {
        return is.deleted;
    }
    let Some(order) = discord::item_order(item) else {
        return false;
    };
    // The only one missing, the oldest or the newest included.
    if before.len() == now.len() + 1
        && now
            .iter()
            .all(|message| before.iter().any(|known| known.item == message.item))
    {
        return true;
    }
    let ordered = |message: &Arc<ChatMessage>| discord::item_order(&message.item);
    let first = now.iter().find_map(ordered);
    let last = now.iter().rev().find_map(ordered);
    // Several of the newest at once: all that's left was there before.
    let newest = || {
        now.iter()
            .all(|message| before.iter().any(|known| known.item == message.item))
    };
    first.is_some_and(|first| first < order) && last.is_some_and(|last| order < last || newest())
}

/// Keeps the viewer on its file as the message is edited: an attachment
/// taken away moves those after it one place back, and the viewer, which
/// knows them by place, showed another's picture or nothing at all over the
/// window. It closes with the file it shows, and when a picture still on its
/// way would come to what's now another file's place.
fn follow_viewed(open: &mut Option<Viewer>, before: &[Arc<ChatMessage>], now: &[Arc<ChatMessage>]) {
    let Some(viewer) = open else { return };
    let Some(was) = before.iter().find(|message| message.item == viewer.item) else {
        return;
    };
    let Some(is) = now.iter().find(|message| message.item == viewer.item) else {
        return;
    };
    // Nothing the viewer shows was among its files: none was taken away.
    if Arc::ptr_eq(was, is) || viewer.index >= was.attachments.len() {
        return;
    }
    // Where the file that was at `index` is now.
    let place = |index: usize| {
        let file = was.attachments.get(index)?;
        if is
            .attachments
            .get(index)
            .is_some_and(|other| same_file(file, other))
        {
            return Some(index);
        }
        is.attachments
            .iter()
            .position(|other| same_file(file, other))
    };
    let clashes = viewer.pictures.iter().any(|(index, picture)| {
        picture.is_none()
            && match place(*index) {
                Some(at) => at != *index,
                None => *index < is.attachments.len(),
            }
    });
    match place(viewer.index) {
        Some(index) if !clashes => {
            viewer.pictures = std::mem::take(&mut viewer.pictures)
                .into_iter()
                .filter_map(|(index, picture)| Some((place(index)?, picture)))
                .collect();
            viewer.index = index;
        }
        _ => *open = None,
    }
}

/// Whether two attachments are one file: by address, whose query (Discord's
/// signature) changes, else by name.
fn same_file(one: &chat::Attachment, other: &chat::Attachment) -> bool {
    let bare = |url: &str| url.split('?').next().unwrap_or_default().to_owned();
    match (&one.url, &other.url) {
        (Some(one), Some(other)) => bare(one) == bare(other),
        _ => one.name == other.name,
    }
}

impl Application {
    /// The listed servers and conversations something open is about: what
    /// [`Self::close_gone`] looks at once the lists changed.
    pub(super) fn open_about(&self) -> Vec<String> {
        let state = &self.state;
        if state.preview {
            return vec![];
        }
        let mut places: Vec<&String> = vec![];
        places.extend(
            state
                .person_dialog
                .iter()
                .filter_map(|open| open.server.as_ref()),
        );
        if let Some(open) = &state.invite {
            places.extend([&open.server, &open.room]);
        }
        places.extend(state.events_dialog.iter().map(|open| &open.server));
        places.extend(state.channel_dialog.iter().map(|open| &open.server));
        places.extend(state.leave.iter().map(|open| &open.place));
        places.extend(state.group_member.iter().map(|open| &open.room));
        places.extend(state.delete_all.iter().map(|open| &open.place));
        places.extend(state.chat_export.iter().map(|open| &open.room));
        if let Some(open) = &state.move_sync {
            places.extend([&open.server, &open.room]);
        }
        places.extend(state.reorder_ask.iter().map(|open| &open.room));
        places.extend(state.notification_settings.iter());
        places.extend(state.end_event.iter().map(|open| &open.server));
        places.extend(state.publish.iter().map(|open| &open.room));
        places.extend(state.follow.iter().map(|open| &open.room));
        places.extend(state.forwarding.iter().flat_map(|open| &open.chosen));
        places.extend(state.switch_voice.iter());
        places.extend(state.pending_watch.iter().map(|(room, _)| room));
        places.extend(state.pending_camera.iter());
        places.extend(state.full_voice.iter());
        places.extend(state.server_guide.iter().map(|open| &open.server));
        places.extend(state.mod_view.iter().map(|open| &open.server));
        places.extend(state.aside.iter().map(|open| &open.room));
        places.extend(state.split.iter());
        places
            .into_iter()
            .filter(|place| {
                state.rooms.iter().any(|room| room.id == **place)
                    || state.servers.iter().any(|server| server.id == **place)
            })
            .cloned()
            .collect()
    }

    /// Whether Discord still has the channel, thread or category `id` names,
    /// listed or not: a channel hidden here isn't deleted.
    fn discord_has(&self, id: &str) -> bool {
        #[cfg(feature = "discord")]
        {
            let Some((guild, channel)) = discord::parse_room(id) else {
                return false;
            };
            self.discord.as_ref().is_some_and(|snapshot| {
                snapshot.servers.iter().any(|server| {
                    server.id == guild
                        && (server.channel(channel).is_some()
                            || server.categories.contains_key(channel))
                })
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = id;
            false
        }
    }

    /// Whether the thread `id` names is still there but no longer this
    /// account's to read, as a private one it was removed from.
    fn thread_lost(&self, id: &str) -> bool {
        #[cfg(feature = "discord")]
        {
            let Some((guild, thread)) = discord::parse_room(id) else {
                return false;
            };
            self.discord.as_ref().is_some_and(|snapshot| {
                snapshot
                    .servers
                    .iter()
                    .filter(|server| server.id == guild)
                    .flat_map(|server| server.threads())
                    .any(|known| {
                        known.id == thread
                            && known.marks.access == backcord_discord::ready::Access::Hidden
                    })
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = id;
            false
        }
    }

    /// Closes what's open about those of `places` ([`Self::open_about`],
    /// before the lists changed) that are no more, and the thread beside
    /// once this account can't read it.
    pub(super) fn close_gone(&mut self, places: Vec<String>) -> Vec<Effect> {
        let mut effects = vec![];
        for place in places {
            let listed = self.state.rooms.iter().any(|room| room.id == place)
                || self.state.servers.iter().any(|server| server.id == place);
            if listed {
                continue;
            }
            if !self.discord_has(&place) {
                effects.extend(self.close_about(&place));
            } else if self
                .state
                .aside
                .as_ref()
                .is_some_and(|open| open.room == place)
                && self.thread_lost(&place)
            {
                effects.extend(self.close_aside());
            }
        }
        // A category is in no list: only Discord's own say whether it's there.
        let category = |id: &String| discord::parse_room(id).is_some() && !self.discord_has(id);
        let asked = self
            .state
            .channel_dialog
            .as_ref()
            .filter(|open| !open.saving)
            .is_some_and(|open| match &open.ask {
                ChannelAsk::Create { parent } => parent.as_ref().is_some_and(category),
                ChannelAsk::Duplicate(room)
                | ChannelAsk::Delete(room)
                | ChannelAsk::Status(room) => category(room),
                // A group is a DM, in no server.
                ChannelAsk::Group(room) => !self.state.rooms.iter().any(|found| found.id == *room),
            });
        if asked && !self.state.preview {
            self.state.channel_dialog = None;
        }
        effects
    }

    /// The inbox's messages from a server that's no longer listed go with it:
    /// they mark something nobody here can open or read any more.
    pub(super) fn forget_left(&mut self) {
        let state = &mut self.state;
        let servers = &state.servers;
        let listed = |message: &chat::InboxMessage| {
            discord::parse_room(&message.room).is_none_or(|(guild, _)| {
                guild == discord::DM_GUILD || {
                    let server = discord::server_id(guild);
                    servers.iter().any(|listed| listed.id == server)
                }
            })
        };
        state.inbox.messages.retain(listed);
        // The other tab's, kept to show at once, too.
        self.put_aside.unreads.retain(listed);
        if let Some((_, mentions)) = &mut self.put_aside.mentions {
            mentions.retain(listed);
        }
    }

    /// Closes everything open about `place`, a server or a conversation that
    /// went. What was already asked of Discord stays until it answers.
    fn close_about(&mut self, place: &str) -> Vec<Effect> {
        let state = &mut self.state;
        state
            .person_dialog
            .take_if(|open| !open.saving && open.server.as_deref() == Some(place));
        state
            .invite
            .take_if(|open| open.server == place || open.room == place);
        state.events_dialog.take_if(|open| open.server == place);
        state.event_sent.retain(|sent| sent.server != place);
        state
            .channel_dialog
            .take_if(|open| !open.saving && open.server == place);
        state
            .leave
            .take_if(|open| !open.leaving && open.place == place);
        state
            .group_member
            .take_if(|open| !open.sending && open.room == place);
        state.delete_all.take_if(|open| open.place == place);
        if state.exporting.is_none() {
            state.chat_export.take_if(|open| open.room == place);
        }
        state
            .move_sync
            .take_if(|open| open.server == place || open.room == place);
        state.reorder_ask.take_if(|open| open.room == place);
        state.notification_settings.take_if(|open| open == place);
        state.end_event.take_if(|open| open.server == place);
        state
            .publish
            .take_if(|open| !open.sending && open.room == place);
        state
            .follow
            .take_if(|open| !open.sending && open.room == place);
        if let Some(open) = &mut state.forwarding {
            open.chosen.retain(|room| room != place);
        }
        state.switch_voice.take_if(|room| room == place);
        state.pending_watch.take_if(|(room, _)| room == place);
        state.pending_camera.take_if(|room| room == place);
        state.full_voice.take_if(|room| room == place);
        state.server_guide.take_if(|open| open.server == place);
        state.mod_view.take_if(|open| open.server == place);
        state.split.take_if(|room| room == place);
        if state.aside.as_ref().is_some_and(|open| open.room == place) {
            return self.close_aside();
        }
        vec![]
    }

    /// Closes what's asked, shown or written about the messages of `room`
    /// deleted between `before` and `now`. Nothing is looked for while
    /// nothing is open.
    pub(super) fn end_deleted(
        &mut self,
        room: &str,
        before: &[Arc<ChatMessage>],
        now: &[Arc<ChatMessage>],
    ) {
        let gone = |item: &str| deleted_since(before, now, item);
        let state = &mut self.state;
        state.confirm_delete_more.retain(|item| !gone(item));
        if state.confirm_delete.as_deref().is_some_and(gone) {
            // Those chosen along with it are still asked about.
            state.confirm_delete = (!state.confirm_delete_more.is_empty())
                .then(|| state.confirm_delete_more.remove(0));
        }
        state.confirm_end_poll.take_if(|item| gone(item));
        if let Some(open) = &mut state.forwarding {
            open.items.retain(|item| !gone(item));
        }
        state.forwarding.take_if(|open| open.items.is_empty());
        state
            .publish
            .take_if(|open| !open.sending && gone(&open.item));
        state.reactions.take_if(|open| gone(&open.item));
        state.viewer.take_if(|open| gone(&open.item));
        follow_viewed(&mut state.viewer, before, now);
        state.select_menu.take_if(|open| gone(&open.item));
        if state
            .compose
            .get(room)
            .is_some_and(|Compose::Reply { item, .. }| gone(item))
        {
            state.compose.remove(room);
        }
        let edited = state.edit.as_ref().is_some_and(|edit| gone(&edit.item));
        if state.asked.as_ref().is_some_and(|asked| gone(&asked.item)) {
            self.forget_asked();
        }
        if edited {
            self.cancel_edit();
        }
    }

    /// The stage's topic dialog, its last error and what Discord hasn't
    /// answered go with the call, or as it moves to another stage; the
    /// dialog changing a live stage's topic and End Stage's question go as
    /// the stage ends.
    pub(super) fn end_stage_asks(&mut self) {
        let servers = &self.state.servers;
        self.ended_event.take_if(|ended| {
            let mut events = servers.iter().flat_map(|server| server.events.iter());
            !events.any(|event| event.active && event.id == *ended)
        });
        let kept = &self.state.stage;
        if kept.editor.is_none() && kept.error.is_none() && !kept.ending && kept.waiting.is_empty()
        {
            return;
        }
        match self.call_stage() {
            None => self.state.stage = StageState::default(),
            Some(stage) if kept.room.as_ref().is_some_and(|room| *room != stage.room) => {
                self.state.stage = StageState::default();
            }
            Some(stage) if stage.topic.is_none() => {
                self.state.stage.ending = false;
                self.state
                    .stage
                    .editor
                    .take_if(|editor| !editor.starting && !editor.busy);
            }
            Some(_) => {}
        }
    }
}
