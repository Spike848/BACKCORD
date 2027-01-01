//! Acting on messages: reactions, deleting, forwarding, retrying, attachments and the image viewer, and loading history.

use super::*;

/// The custom emoji of `message` a reaction key means: Discord's `name:id`,
/// as the pickers have it, or the `:name:` its shown reactions go by.
fn custom_of<'m>(message: &'m ChatMessage, key: &str) -> Option<&'m chat::CustomEmoji> {
    if key.starts_with(':') {
        return message.emoji.iter().find(|emoji| emoji.text == key);
    }
    let (_, id) = key.rsplit_once(':')?;
    message
        .emoji
        .iter()
        .find(|emoji| !id.is_empty() && emoji.id == id)
}

/// The reaction `message` shows for `key`, however the key names it.
fn reaction_there<'m>(message: &'m ChatMessage, key: &str) -> Option<&'m Reaction> {
    let shown = custom_of(message, key).map_or(key, |emoji| emoji.text.as_str());
    message
        .reactions
        .iter()
        .find(|reaction| reaction.key == key || reaction.key == shown)
}

/// The key a use of the reaction `key` is counted under: a Discord custom
/// emoji's `name:id`, which any message takes, for the `:name:` clicked on
/// this one, without the `~1` that tells it from another of its name here.
fn counted_key(message: &ChatMessage, key: &str) -> String {
    let id = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
    match custom_of(message, key) {
        Some(emoji) if key.starts_with(':') && id(&emoji.id) => {
            let name = emoji.text.trim_matches(':');
            let name = name.split_once('~').map_or(name, |(name, _)| name);
            format!("{name}:{}", emoji.id)
        }
        _ => key.to_owned(),
    }
}

impl Application {
    pub(super) fn react(&mut self, item: String, key: String) -> Vec<Effect> {
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        let Some(message) = self
            .state
            .message(&item)
            .filter(|message| message.can_react)
        else {
            return vec![];
        };
        let there = reaction_there(message, &key);
        let counted = counted_key(message, &key);
        let adding = !there.is_some_and(|reaction| reaction.mine);
        // A reaction nobody added yet needs leave to add any; adding to one
        // there, or taking one's own back, doesn't.
        let allowed = match self.state.reacts_in(&room) {
            Reacts::Any => true,
            Reacts::Existing => there.is_some(),
            Reacts::None => false,
        };
        if !allowed {
            return vec![];
        }
        if adding {
            *self.reaction_uses.entry(counted).or_default() += 1;
        }
        if self.state.preview {
            // By the key it's shown under, however this one names it.
            let key = there.map_or(key, |reaction| reaction.key.clone());
            self.update_sample(&room, &item, |message| {
                if let Some(index) = message
                    .reactions
                    .iter()
                    .position(|reaction| reaction.key == key)
                {
                    let reaction = &mut message.reactions[index];
                    reaction.mine = !reaction.mine;
                    reaction.count = if reaction.mine {
                        reaction.count + 1
                    } else {
                        reaction.count.saturating_sub(1)
                    };
                    if reaction.count == 0 {
                        message.reactions.remove(index);
                    }
                } else {
                    message.reactions.push(Reaction {
                        key,
                        count: 1,
                        mine: true,
                        ..Reaction::default()
                    });
                }
            });
            vec![]
        } else {
            vec![Effect::Backend(Command::React { room, item, key })]
        }
    }

    /// A super reaction, as Discord's picker toggle sends it: this account's
    /// own, added or taken back, where it may react at all and has Nitro.
    pub(super) fn super_react(&mut self, item: String, key: String) -> Vec<Effect> {
        if self.state.preview || !self.discord_nitro() {
            return vec![];
        }
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        let Some(message) = self
            .state
            .message(&item)
            .filter(|message| message.can_react)
        else {
            return vec![];
        };
        let there = reaction_there(message, &key);
        let counted = counted_key(message, &key);
        // Taking a super reaction back, or adding to one there, needs no
        // leave to start a reaction.
        let allowed = match self.state.reacts_in(&room) {
            Reacts::Any => true,
            Reacts::Existing => there.is_some(),
            Reacts::None => false,
        };
        if !allowed {
            return vec![];
        }
        if !there.is_some_and(|reaction| reaction.burst_mine) {
            *self.reaction_uses.entry(counted).or_default() += 1;
        }
        vec![Effect::Backend(Command::SuperReact { room, item, key })]
    }

    pub(super) fn request_delete(&mut self, item: String) -> Vec<Effect> {
        if self
            .state
            .message(&item)
            .is_some_and(|message| message.can_delete)
        {
            self.state.confirm_delete = Some(item);
            self.state.confirm_delete_more.clear();
        }
        vec![]
    }

    /// Asks once before deleting several messages: those of `items` this
    /// account may delete.
    pub(super) fn request_delete_many(&mut self, items: Vec<String>) -> Vec<Effect> {
        let mut deletable = items.into_iter().filter(|item| {
            self.state
                .message(item)
                .is_some_and(|message| message.can_delete && !message.deleted)
        });
        let Some(first) = deletable.next() else {
            return vec![];
        };
        self.state.confirm_delete_more = deletable.collect();
        self.state.confirm_delete = Some(first);
        vec![]
    }

    pub(super) fn delete_now(&mut self, item: String) -> Vec<Effect> {
        if !self
            .state
            .message(&item)
            .is_some_and(|message| message.can_delete)
        {
            return vec![];
        }
        if self.state.confirm_delete.as_ref() == Some(&item) {
            self.state.confirm_delete = None;
        }
        self.delete_message(item)
    }

    /// Whether a message's menu offers Mark Unread, as Discord's client
    /// does: on a sent message in a Discord channel or DM, or in a thread
    /// this account is in and that isn't archived, since Discord's client
    /// would join it or open it again first.
    pub fn marks_unread(&self, item: &str) -> bool {
        let Some(room) = self.state.room_of(item) else {
            return false;
        };
        Network::of(room) == Network::Discord
            && discord::item_order(item).is_some()
            && self
                .state
                .message(item)
                .is_some_and(|message| message.delivery == chat::Delivery::Sent)
            && self
                .thread_state(room)
                .is_none_or(|(joined, archived)| joined && !archived)
    }

    /// Marks a Discord message's channel unread from it on, as Discord's
    /// client does: read up to the newest message loaded before it, or
    /// else up to the millisecond before it, with as many mentions as the
    /// loaded messages after that call on this account, every one in a DM.
    /// The "New" divider goes above it, and the channel stays unread while
    /// it shows.
    pub(super) fn mark_unread(&mut self, item: String) -> Vec<Effect> {
        if !self.marks_unread(&item) {
            return vec![];
        }
        let (Some(room), Some(order)) = (
            self.state.room_of(&item).cloned(),
            discord::item_order(&item),
        ) else {
            return vec![];
        };
        let aside = self
            .state
            .aside
            .as_ref()
            .is_some_and(|aside| aside.room == room);
        let (last, mentions) = {
            let messages = match &self.state.aside {
                Some(beside) if aside => &beside.messages,
                _ => &self.state.messages,
            };
            let last = messages
                .iter()
                .filter_map(|message| discord::item_order(&message.item))
                .filter(|&earlier| earlier < order)
                .max()
                .unwrap_or(((order >> 22).saturating_sub(1)) << 22);
            let dm =
                discord::parse_room(&room).is_some_and(|(guild, _)| guild == discord::DM_GUILD);
            let mentions = messages
                .iter()
                .filter(|message| {
                    discord::item_order(&message.item).is_some_and(|later| later > last)
                        && !message.own
                        && (dm || message.mentions_me)
                })
                .count() as u64;
            (last, mentions)
        };
        self.held_unread = Some(room.clone());
        if !aside {
            self.state.first_unread = Some(item);
            self.state.caught_up = false;
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::MarkUnread {
                room,
                last,
                mentions,
                sync: self.state.sync_discord_reads,
            },
        ))]
    }

    pub(super) fn pin_message(&mut self, item: String) -> Vec<Effect> {
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        let Some(pinned) = self
            .state
            .message(&item)
            .filter(|message| message.can_pin)
            .map(|message| !message.pinned)
        else {
            return vec![];
        };
        if self.state.preview {
            self.update_sample(&room, &item, |message| message.pinned = pinned);
            vec![]
        } else {
            vec![Effect::Backend(Command::Pin { room, item, pinned })]
        }
    }

    pub(super) fn start_forward(&mut self, items: Vec<String>) -> Vec<Effect> {
        let Some(room) = items
            .first()
            .and_then(|item| self.state.room_of(item))
            .cloned()
        else {
            return vec![];
        };
        // Matrix forwards only from a verified device.
        let discord = Network::of(&room) == Network::Discord;
        let allowed = self.state.preview || self.state.trusted || discord;
        let mut seen = HashSet::new();
        let messages: Vec<_> = items
            .iter()
            .filter(|item| seen.insert(item.as_str()))
            .filter(|item| self.state.room_of(item) == Some(&room))
            .filter_map(|item| self.state.message(item))
            .filter(|message| allowed && message.can_forward)
            .collect();
        self.state.forwarding = (!messages.is_empty()).then(|| Forwarding {
            quote: match messages.as_slice() {
                [message] => match message.attachments.first() {
                    Some(attachment) if message.body.is_empty() => attachment.name.clone(),
                    _ => message.snippet(),
                },
                several => several
                    .iter()
                    .map(|message| match message.attachments.first() {
                        Some(attachment) if message.body.is_empty() => attachment.name.clone(),
                        _ => message.snippet(),
                    })
                    .collect::<Vec<_>>()
                    .join(" · "),
            },
            items: messages
                .iter()
                .map(|message| message.item.clone())
                .collect(),
            room,
            ..Default::default()
        });
        // Discord's dialog ranks places by how much they're used, which
        // Discord's settings count.
        if self.state.forwarding.is_some() && discord {
            return self.ask_places_used();
        }
        vec![]
    }

    /// Chooses a conversation to forward to, up to [`FORWARD_LIMIT`] of
    /// them, or leaves one chosen out.
    pub(super) fn choose_forward(&mut self, target: String) -> Vec<Effect> {
        let allowed = self.state.forwarding.as_ref().is_some_and(|forwarding| {
            self.state.rooms.iter().any(|room| {
                room.id == target
                    && self.state.can_forward_to(&forwarding.room, room)
                    && self.forward_refusal(room).is_none()
            }) || (Network::of(&forwarding.room) == Network::Discord
                && !self.state.preview
                && discord::target_person(&target)
                    .is_some_and(|user| self.state.friends.iter().any(|friend| friend.id == user)))
        });
        if let Some(forwarding) = &mut self.state.forwarding {
            if let Some(at) = forwarding.chosen.iter().position(|id| *id == target) {
                forwarding.chosen.remove(at);
            } else if allowed && forwarding.chosen.len() < FORWARD_LIMIT {
                forwarding.chosen.push(target);
                // Choosing one clears the search, as in Discord's dialog,
                // which then lists those chosen first.
                if !forwarding.query.is_empty() {
                    forwarding.query.clear();
                    forwarding.pinned = forwarding.chosen.clone();
                }
            }
        }
        vec![]
    }

    /// Searches the forward dialog's places for `query`. Those chosen by
    /// then list first once it's empty again.
    pub(super) fn search_forward(&mut self, query: String) -> Vec<Effect> {
        if let Some(forwarding) = &mut self.state.forwarding
            && forwarding.query != query
        {
            forwarding.query = query;
            forwarding.pinned = forwarding.chosen.clone();
        }
        vec![]
    }

    pub(super) fn confirm_delete(&mut self) -> Vec<Effect> {
        let more = std::mem::take(&mut self.state.confirm_delete_more);
        let Some(item) = self.state.confirm_delete.take() else {
            return vec![];
        };
        let mut effects = self.delete_message(item);
        for item in more {
            effects.extend(self.delete_message(item));
        }
        // Several go as one paced job, so none is lost to Discord's limits.
        self.pace(effects)
    }

    fn delete_message(&mut self, item: String) -> Vec<Effect> {
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        if self
            .state
            .compose
            .get(&room)
            .is_some_and(|Compose::Reply { item: target, .. }| target == &item)
        {
            self.finish_compose(&room);
        }
        // A deleted message can't be edited.
        if self
            .state
            .edit
            .as_ref()
            .is_some_and(|edit| edit.item == item)
        {
            self.state.edit = None;
        }
        if self.state.preview {
            self.update_sample(&room, &item, |message| {
                message.body = "Message deleted".into();
                message.deleted = true;
                message.reactions.clear();
                message.can_reply = false;
                message.can_edit = false;
                message.can_delete = false;
                message.can_react = false;
                message.can_forward = false;
            });
            vec![]
        } else {
            // Clean Delete scrubs only one's own messages, which one may edit.
            let scrub = crate::security::clean_delete()
                && self
                    .state
                    .message(&item)
                    .is_some_and(|message| message.can_edit);
            vec![Effect::Backend(Command::Delete { room, item, scrub })]
        }
    }

    pub(super) fn save_attachment(
        &mut self,
        item: String,
        index: usize,
        path: PathBuf,
    ) -> Vec<Effect> {
        // Save All Attachments asks for all of its files before any comes.
        self.save_error = None;
        if self.state.preview {
            return vec![];
        }
        let there = self
            .state
            .message(&item)
            .is_some_and(|message| index < message.attachments.len());
        // It went while the system's dialog was up, or another conversation
        // was opened.
        let Some(room) = self.state.room_of(&item).filter(|_| there).cloned() else {
            self.state.notice = Some(
                "Couldn't save the file: its message isn't loaded any more. Open its conversation and try again."
                    .into(),
            );
            return vec![];
        };
        vec![Effect::Backend(Command::SaveAttachment {
            room,
            item,
            index,
            path,
        })]
    }

    /// Fast PFP: downloads a message's picture beside the temporary files,
    /// then opens the profile editor with it as the avatar or banner.
    pub(super) fn set_picture_from(
        &mut self,
        item: String,
        index: usize,
        kind: chat::ProfilePicture,
    ) -> Vec<Effect> {
        let Some(attachment) = self
            .state
            .message(&item)
            .and_then(|message| message.attachments.get(index))
            .filter(|attachment| attachment.image || attachment.video)
        else {
            return vec![];
        };
        let extension = attachment
            .name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .filter(|extension| ["png", "jpg", "jpeg", "gif", "webp"].contains(&extension.as_str()))
            .unwrap_or_else(|| "png".into());
        // Named as the cropper's, so it's removed once read.
        let path = chat::cut_path("message", &extension);
        self.fast_picture = Some((kind, path.clone(), false));
        self.save_attachment(item, index, path)
    }

    pub(super) fn copy_attachment(&self, item: String, index: usize) -> Vec<Effect> {
        if self.state.preview
            || !self
                .state
                .message(&item)
                .and_then(|message| message.attachments.get(index))
                .is_some_and(|attachment| attachment.url.is_some())
        {
            return vec![];
        }
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        vec![Effect::Backend(Command::CopyAttachment {
            room,
            item,
            index,
        })]
    }

    pub(super) fn play_video(
        &self,
        item: String,
        index: usize,
        (width, height): (u32, u32),
    ) -> Vec<Effect> {
        let video = self
            .state
            .message(&item)
            .and_then(|message| message.attachments.get(index))
            .is_some_and(|attachment| attachment.video);
        let Some(room) = self.state.room_of(&item).cloned().filter(|_| video) else {
            return vec![];
        };
        vec![Effect::Backend(Command::PlayVideo {
            room,
            item,
            index,
            width,
            height,
            speakers: self.state.voice.speaker.clone(),
        })]
    }

    /// Readies the item's video, voice message or sound file the pointer is
    /// on.
    pub(super) fn warm_video(&self, item: String, index: usize) -> Vec<Effect> {
        let plays = self.playable_sound(&item, index)
            || self
                .state
                .message(&item)
                .and_then(|message| message.attachments.get(index))
                .is_some_and(|attachment| attachment.video);
        let Some(room) = self.state.room_of(&item).cloned().filter(|_| plays) else {
            return vec![];
        };
        vec![Effect::Backend(Command::WarmVideo { room, item, index })]
    }

    /// Whether the item's attachment `index` plays in place: a voice
    /// message's recording, or a sound file sent on Discord.
    fn playable_sound(&self, item: &str, index: usize) -> bool {
        self.state.message(item).is_some_and(|message| {
            (index == 0 && message.voice.is_some())
                || message.attachments.get(index).is_some_and(|attachment| {
                    attachment.url.is_some() && chat::is_audio_file(&attachment.name)
                })
        })
    }

    /// Plays a voice message or sound file, from where it paused, or
    /// pauses it while it plays. The button changes at once; the backend's
    /// [`Event::VoiceMessage`] follows.
    pub(super) fn toggle_voice_message(&mut self, item: String, index: usize) -> Vec<Effect> {
        let playable = self.playable_sound(&item, index);
        let Some(room) = self.state.room_of(&item).cloned().filter(|_| playable) else {
            return vec![];
        };
        let playback = &mut self.state.voice_message;
        if let Some(playing) = playback
            .as_mut()
            .filter(|playing| playing.item == item && playing.index == index && playing.playing)
        {
            playing.playing = false;
            return vec![Effect::Backend(Command::PauseVoiceMessage)];
        }
        // Where it paused, when it's this one.
        let paused = playback
            .as_ref()
            .filter(|paused| paused.item == item && paused.index == index && paused.error.is_none())
            .map(|paused| (paused.position_ms, paused.duration_ms));
        *playback = Some(chat::VoicePlayback {
            room: room.clone(),
            item: item.clone(),
            index,
            duration_ms: paused.and_then(|(_, duration)| duration),
            loading: paused.is_none(),
            playing: true,
            position_ms: paused.map_or(0, |(position, _)| position),
            error: None,
        });
        vec![Effect::Backend(Command::PlayVoiceMessage {
            room,
            item,
            index,
            speakers: self.state.voice.speaker.clone(),
            tuning: self.state.voice_tuning,
        })]
    }

    /// Plays a recording before it's sent, from where it paused, or pauses
    /// it while it plays; it shows as the voice message playing.
    pub(super) fn play_recording(&mut self, room: String, path: std::path::PathBuf) -> Vec<Effect> {
        let item = chat::recorded_item(&path);
        let playback = &mut self.state.voice_message;
        if let Some(playing) = playback
            .as_mut()
            .filter(|playing| playing.item == item && playing.playing)
        {
            playing.playing = false;
            return vec![Effect::Backend(Command::PauseVoiceMessage)];
        }
        let paused = playback
            .as_ref()
            .filter(|paused| paused.item == item && paused.error.is_none())
            .map(|paused| (paused.position_ms, paused.duration_ms));
        *playback = Some(chat::VoicePlayback {
            room: room.clone(),
            item: item.clone(),
            index: 0,
            duration_ms: paused.and_then(|(_, duration)| duration),
            loading: paused.is_none(),
            playing: true,
            position_ms: paused.map_or(0, |(position, _)| position),
            error: None,
        });
        vec![Effect::Backend(Command::PlayVoiceMessage {
            room,
            item,
            index: 0,
            speakers: self.state.voice.speaker.clone(),
            tuning: self.state.voice_tuning,
        })]
    }

    /// Stops a recording playing before it's sent, as it's sent or thrown
    /// away.
    pub(super) fn stop_recording(&mut self) -> Vec<Effect> {
        let recorded = self
            .state
            .voice_message
            .as_ref()
            .is_some_and(|playing| playing.item.starts_with(chat::RECORDED));
        if !recorded {
            return vec![];
        }
        self.state.voice_message = None;
        vec![Effect::Backend(Command::StopVoiceMessage)]
    }

    /// Moves a voice message `fraction` of the way through, from 0 to 1, as
    /// its waveform is clicked or dragged: the one playing or paused goes on
    /// from there as it was, and another waits there paused in its place, as
    /// in Discord. Its waveform and time follow at once; the backend's
    /// [`Event::VoiceMessage`] follows.
    pub(super) fn move_voice_message(
        &mut self,
        item: String,
        index: usize,
        fraction: f32,
    ) -> Vec<Effect> {
        if !self.playable_sound(&item, index) {
            return vec![];
        }
        // A voice message says how long it is; a sound file once it opened.
        let shown = self
            .state
            .voice_message
            .as_ref()
            .filter(|shown| shown.item == item && shown.index == index);
        let voice = self
            .state
            .message(&item)
            .and_then(|message| message.voice.as_ref())
            .filter(|_| index == 0)
            .map(|voice| voice.duration_ms);
        let Some(duration) = voice.or_else(|| shown.and_then(|shown| shown.duration_ms)) else {
            return vec![];
        };
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        let at_ms = (f64::from(fraction.clamp(0.0, 1.0)) * duration as f64) as u64;
        let playback = &mut self.state.voice_message;
        match playback
            .as_mut()
            .filter(|shown| shown.item == item && shown.index == index && shown.error.is_none())
        {
            Some(shown) => shown.position_ms = at_ms,
            None => {
                *playback = Some(chat::VoicePlayback {
                    room: room.clone(),
                    item: item.clone(),
                    index,
                    duration_ms: Some(duration),
                    loading: true,
                    playing: false,
                    position_ms: at_ms,
                    error: None,
                });
            }
        }
        vec![Effect::Backend(Command::MoveVoiceMessage {
            room,
            item,
            index,
            at_ms,
            speakers: self.state.voice.speaker.clone(),
            tuning: self.state.voice_tuning,
        })]
    }

    /// Plays the voice message playing, if one is, as fast and loud as now
    /// chosen.
    pub(super) fn tune_voice_message(&self) -> Vec<Effect> {
        match &self.state.voice_message {
            Some(_) => vec![Effect::Backend(Command::TuneVoiceMessage(
                self.state.voice_tuning,
            ))],
            None => vec![],
        }
    }

    pub(super) fn view_image(&mut self, item: String, index: usize) -> Vec<Effect> {
        if !self
            .state
            .message(&item)
            .filter(|message| message.opens_pictures())
            .and_then(|message| message.attachments.get(index))
            .is_some_and(|attachment| attachment.image)
        {
            return vec![];
        }
        self.state.viewer = Some(Viewer {
            item,
            index,
            pictures: HashMap::new(),
        });
        self.load_image()
    }

    pub(super) fn step_image(&mut self, step: isize) -> Vec<Effect> {
        let Some(viewer) = &self.state.viewer else {
            return vec![];
        };
        let images: Vec<usize> = self
            .state
            .message(&viewer.item)
            .into_iter()
            .flat_map(|message| message.attachments.iter().enumerate())
            .filter(|(_, attachment)| attachment.image)
            .map(|(index, _)| index)
            .collect();
        let Some(at) = images.iter().position(|index| *index == viewer.index) else {
            return vec![];
        };
        let next = images[(at as isize + step).rem_euclid(images.len() as isize) as usize];
        if let Some(viewer) = &mut self.state.viewer {
            viewer.index = next;
        }
        self.load_image()
    }

    pub(super) fn earlier(&mut self) -> Vec<Effect> {
        // The room's messages didn't come: it's asked for anew.
        if !self.state.room_ready
            && !self.state.preview
            && let Some(room) = self.state.selected.clone()
            && std::mem::take(&mut self.state.history_failed)
        {
            return vec![Effect::Backend(Command::Open(room))];
        }
        // A window on its way has its own start.
        if self.state.preview
            || self.state.busy
            || !self.state.room_ready
            || self.focusing
            || self.state.loading_history
            || self.state.history_start
            || !self.state.shows_text()
        {
            return vec![];
        }
        self.state.loading_history = true;
        self.state.history_failed = false;
        vec![Effect::Backend(Command::Earlier(
            self.state.selected.clone().expect("selected room exists"),
        ))]
    }

    /// Forwards the message to the conversations chosen, then `note` to
    /// each as a message of its own, as Discord's client does: the dialog
    /// closes, and with one conversation chosen, it opens. Discord's slowmode
    /// channels get the forward alone.
    pub(super) fn forward(&mut self, note: String) -> Vec<Effect> {
        let Some(mut forwarding) = self
            .state
            .forwarding
            .take_if(|forwarding| !forwarding.chosen.is_empty())
        else {
            return vec![];
        };
        // Discord's `@silent` at the start notifies nobody of either.
        let silent_note = note
            .strip_prefix("@silent")
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
            .filter(|_| Network::of(&forwarding.room) == Network::Discord);
        let silent = silent_note.is_some();
        let added = silent_note.unwrap_or(&note).trim();
        let mut effects = vec![];
        for target in &forwarding.chosen {
            let slowed = self
                .state
                .rooms
                .iter()
                .any(|room| room.id == *target && room.slowed);
            // As a message typed there goes out: mentions, emoji and links
            // as Discord has them, and encrypted where the chat is.
            let note = (!added.is_empty() && !slowed)
                .then(|| self.outgoing_body(target, added))
                .filter(|note| !note.is_empty())
                .map(|note| {
                    if self.state.preview {
                        note
                    } else {
                        Self::sealed_body(target, note)
                    }
                });
            if self.state.preview {
                self.forward_sample(&forwarding, target, note);
            } else {
                effects.push(Effect::Backend(Command::Forward {
                    room: forwarding.room.clone(),
                    items: forwarding.items.clone(),
                    target: target.clone(),
                    note,
                    silent,
                }));
            }
        }
        if let [target] = forwarding.chosen.as_slice()
            && discord::target_person(target).is_none()
        {
            effects.extend(self.dispatch(Action::OpenChat(target.clone())));
        }
        forwarding.note = note;
        forwarding.error = None;
        if self.state.preview {
            self.state.notice = Some("Message forwarded.".into());
        } else {
            self.forwards.push(ForwardSent {
                waiting: forwarding.chosen.clone(),
                failed: vec![],
                left: HashMap::new(),
                notes_unsent: vec![],
                forwarding,
            });
        }
        effects
    }

    /// Adds the forward to the preview's samples of `target`, with `note`.
    fn forward_sample(&mut self, forwarding: &Forwarding, target: &str, note: Option<String>) {
        let originals: Vec<Arc<ChatMessage>> = forwarding
            .items
            .iter()
            .filter_map(|item| {
                self.samples
                    .get(&forwarding.room)?
                    .iter()
                    .find(|message| message.item == *item)
                    .cloned()
            })
            .collect();
        if originals.is_empty() {
            return;
        }
        let sample = |body: String, formatted, attachments, forwarded| {
            let item = uuid::Uuid::new_v4().to_string();
            Arc::new(ChatMessage {
                id: item.clone(),
                item,
                author: "You".into(),
                sender: "You".into(),
                time: "Local preview".into(),
                own: true,
                body,
                formatted,
                attachments,
                forwarded,
                ..sample_actions()
            })
        };
        let messages = self.samples.entry(target.to_owned()).or_default();
        for message in originals {
            messages.push(sample(
                message.body.clone(),
                message.formatted,
                message.attachments.clone(),
                true,
            ));
        }
        if let Some(note) = note {
            messages.push(sample(note, true, vec![], false));
        }
        if self.state.selected.as_deref() == Some(target) {
            self.state.messages = Arc::new(messages.clone());
        }
    }

    /// Notes a forward's result in one conversation. Once each of them has
    /// answered, the dialog opens again for those it failed in, with why.
    pub(super) fn forwarded(&mut self, room: String, result: Result<(), ForwardFailure>) {
        let Some(at) = self
            .forwards
            .iter()
            .position(|sent| sent.waiting.contains(&room))
        else {
            return;
        };
        let sent = &mut self.forwards[at];
        sent.waiting.retain(|waiting| *waiting != room);
        match result {
            Ok(()) => {}
            Err(ForwardFailure::Forward(why)) => sent.failed.push((room, why)),
            Err(ForwardFailure::Partly { left, why }) => {
                sent.left.insert(room.clone(), left);
                sent.failed.push((room, why));
            }
            Err(ForwardFailure::Note(why)) => sent.notes_unsent.push((room, why)),
        }
        if !sent.waiting.is_empty() {
            return;
        }
        let ForwardSent {
            mut forwarding,
            failed,
            left,
            notes_unsent,
            ..
        } = self.forwards.remove(at);
        // The dialog opens again for the messages still to go alone, so none
        // is posted twice; where others are left, a notice says so.
        let items = failed
            .first()
            .and_then(|(room, _)| left.get(room).cloned())
            .unwrap_or_else(|| forwarding.items.clone());
        let (failed, others): (Vec<_>, Vec<_>) = failed
            .into_iter()
            .partition(|(room, _)| left.get(room).unwrap_or(&forwarding.items) == &items);
        let places = |rooms: &[(String, String)]| {
            rooms
                .iter()
                .map(|(id, _)| {
                    self.state
                        .rooms
                        .iter()
                        .find(|room| room.id == *id)
                        .map(|room| self.state.destination(room))
                        .or_else(|| self.state.forward_person_name(id))
                        .unwrap_or_else(|| id.clone())
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (unsent, unforwarded) = (places(&notes_unsent), places(&failed));
        let beside = others.first().map(|(_, why)| {
            let there = places(&others);
            format!("The message couldn't be forwarded to {there}: {why}")
        });
        if let Some((_, why)) = notes_unsent.first() {
            self.state.notice = Some(format!(
                "Forwarded, but the message you added didn't go to {unsent}: {why}"
            ));
        } else if failed.is_empty() {
            self.state.notice = Some("Message forwarded.".into());
        }
        let Some((_, why)) = failed.first() else {
            return;
        };
        forwarding.error = Some(format!(
            "The message couldn't be forwarded to {unforwarded}: {why}"
        ));
        if beside.is_some() {
            self.state.notice = beside;
        }
        forwarding.items = items;
        forwarding.chosen = failed.into_iter().map(|(id, _)| id).collect();
        // They list first, as Discord's dialog opens again with them chosen.
        forwarding.query.clear();
        forwarding.pinned.clone_from(&forwarding.chosen);
        // Another forward's dialog, opened since, stays, and a notice says
        // what this one's would.
        if self.state.forwarding.is_none() {
            self.state.forwarding = Some(forwarding);
        } else {
            self.state.notice = forwarding.error;
        }
    }

    pub(super) fn queue_action(
        &self,
        item: String,
        command: impl FnOnce(String, String) -> Command,
    ) -> Vec<Effect> {
        if self.state.preview
            || !self
                .state
                .message(&item)
                .is_some_and(|message| message.delivery != chat::Delivery::Sent)
        {
            return vec![];
        }
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        vec![Effect::Backend(command(room, item))]
    }

    pub(super) fn update_sample(
        &mut self,
        room: &str,
        item: &str,
        change: impl FnOnce(&mut ChatMessage),
    ) {
        if let Some(messages) = self.samples.get_mut(room)
            && let Some(message) = messages.iter_mut().find(|message| message.item == item)
        {
            change(Arc::make_mut(message));
            self.state.messages = Arc::new(messages.clone());
        }
    }

    /// Downloads the viewer's image at viewing size, unless it has it or is
    /// getting it. The preview shows until it arrives.
    pub(super) fn load_image(&mut self) -> Vec<Effect> {
        let Some(room) = self
            .state
            .viewer
            .as_ref()
            .and_then(|viewer| self.state.room_of(&viewer.item))
            .cloned()
        else {
            return vec![];
        };
        let Some(viewer) = &mut self.state.viewer else {
            return vec![];
        };
        if self.state.preview || viewer.pictures.contains_key(&viewer.index) {
            return vec![];
        }
        viewer.pictures.insert(viewer.index, None);
        vec![Effect::Backend(Command::ViewImage {
            room,
            item: viewer.item.clone(),
            index: viewer.index,
            ahead: false,
        })]
    }

    /// The pointer came onto an image in the timeline: it's fetched at
    /// viewing size ahead of a click, so the viewer opens with it. One at a
    /// time; while the viewer is open, only another picture of its message,
    /// the one it steps to next.
    pub(super) fn image_ahead(&self, item: String, index: usize) -> Vec<Effect> {
        let image = self
            .state
            .message(&item)
            .filter(|message| message.opens_pictures())
            .and_then(|message| message.attachments.get(index))
            .is_some_and(|attachment| attachment.image);
        let held = self
            .state
            .viewer
            .as_ref()
            .is_some_and(|viewer| viewer.item != item || viewer.pictures.contains_key(&index));
        // An original can be a hundred megabytes, too much for a pointer
        // resting on it.
        let too_much = self.state.viewer.is_none() && crate::extras::original_images();
        let saving = crate::data_saver::on();
        if self.state.preview || held || too_much || saving || !image {
            return vec![];
        }
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        vec![Effect::Backend(Command::ViewImage {
            room,
            item,
            index,
            ahead: true,
        })]
    }

    /// Brings a message of the selected room into view: at once when the
    /// timeline has it, else once the messages around it, which the backend
    /// loads in place of the timeline, come.
    pub(super) fn jump(&mut self, item: String, unread: bool) -> Vec<Effect> {
        self.seek_left = false;
        self.seeking = Some(Seeking {
            item: item.clone(),
            unread,
            since: None,
        });
        // While a window is on its way, it would replace what's loaded: the
        // messages around this one are asked for instead of it.
        if self.state.preview
            || (!self.focusing
                && self
                    .state
                    .messages
                    .iter()
                    .any(|message| message.item == item))
        {
            return self.seek();
        }
        self.focus(item)
    }

    /// Jump to Date: brings the selected room's first message from `since`
    /// on into view. When the messages loaded hold that moment, or in the
    /// preview, it's among them; else a Discord channel loads those around
    /// the snowflake of `since`, which Discord answers whether or not a
    /// message has it.
    pub(super) fn jump_to_date(&mut self, since: u64) -> Vec<Effect> {
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        if !self.state.may_jump_to_date(&room) {
            return vec![];
        }
        let item = discord::item_at(since);
        self.seeking = Some(Seeking {
            item: item.clone(),
            unread: false,
            since: Some(since),
        });
        let messages = &self.state.messages;
        let held = !self.focusing
            && messages
                .first()
                .is_some_and(|first| first.timestamp != 0 && first.timestamp < since)
            && (!self.state.detached || messages.iter().any(|message| message.timestamp >= since));
        if self.state.preview || held {
            return self.seek();
        }
        self.focus(item)
    }

    /// Opens a room, unless it's open, and brings its message into view.
    pub(super) fn jump_in_room(&mut self, room: String, item: String) -> Vec<Effect> {
        let mut effects = vec![];
        // A voice channel's message shows in its chat.
        if self.state.selected.as_ref() != Some(&room) || !self.state.shows_text() {
            effects = self.open(room.clone(), true);
        }
        if self.state.selected.as_ref() == Some(&room) {
            // The messages around this one show, not those around the last
            // read, which an unread room opening asks for: the answer to
            // both would be taken for this one's.
            effects.retain(|effect| {
                !matches!(effect, Effect::Backend(Command::Around { room: around, .. }) if *around == room)
            });
            effects.extend(self.jump(item, false));
        } else if self.pending_open.as_ref() == Some(&room) {
            // A thread asked for: it opens on the message once it's listed.
            self.pending_jump = Some((room, item));
        } else if effects.is_empty()
            && self.state.discord_online
            && !self.state.preview
            && Network::of(&room) == Network::Discord
        {
            self.state.notice = Some(
                "BACKCORD can't open that conversation. It may be closed, or in a server you left."
                    .into(),
            );
        }
        effects
    }

    /// Asks for the messages around an item of the selected room, which show
    /// in place of its timeline. Pages on their way are for what shows now,
    /// which the backend drops.
    pub(super) fn focus(&mut self, item: String) -> Vec<Effect> {
        let Some(room) = self
            .state
            .selected_room()
            .filter(|room| self.state.shows_text() && !room.locked)
            .map(|room| room.id.clone())
        else {
            self.seeking = None;
            return vec![];
        };
        self.focusing = true;
        self.state.loading_history = false;
        self.state.history_failed = false;
        self.state.loading_later = false;
        self.state.later_failed = false;
        vec![Effect::Backend(Command::Around { room, item })]
    }

    /// Loads the page after a window's newest message, as the timeline does
    /// when scrolled near its end.
    pub(super) fn later(&mut self) -> Vec<Effect> {
        if self.state.preview
            || self.state.busy
            || !self.state.room_ready
            || !self.state.detached
            || self.state.loading_later
            || self.focusing
        {
            return vec![];
        }
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        self.state.loading_later = true;
        self.state.later_failed = false;
        vec![Effect::Backend(Command::Later(room))]
    }

    /// Shows the newest messages again in place of a window of older ones,
    /// or of the one on its way.
    pub(super) fn jump_to_present(&mut self) -> Vec<Effect> {
        if !self.state.detached && !self.focusing {
            return vec![];
        }
        let Some(room) = self.state.selected.clone() else {
            return vec![];
        };
        self.state.detached = false;
        self.focusing = false;
        self.seek_left = self.seeking.take().is_some();
        self.state.loading_later = false;
        self.state.later_failed = false;
        self.state.loading_history = false;
        self.state.history_failed = false;
        // Where the newest messages start is known once they show: until
        // then the window does, and its start isn't theirs to load before.
        vec![Effect::Backend(Command::Present(room))]
    }

    /// Takes in how loading history for the selected room ended.
    pub(super) fn history_loaded(
        &mut self,
        direction: chat::Direction,
        history: chat::History,
    ) -> Vec<Effect> {
        // A newest page that reached the window being read is said as a later
        // one.
        self.state.newest_loaded |= match history {
            chat::History::Loaded { present, .. } => {
                direction == chat::Direction::Latest
                    || direction == chat::Direction::Later && present
            }
            chat::History::Failed => false,
        };
        match direction {
            chat::Direction::Latest => return self.latest_loaded(history),
            chat::Direction::Earlier => self.state.loading_history = false,
            chat::Direction::Later => self.state.loading_later = false,
            // The window comes next, as a timeline. A room opening again may
            // say what it kept first, and the jump waits on for its own.
            chat::Direction::Around
                if !self.focusing && !(self.divider_waits && self.seeking.is_some()) =>
            {
                return vec![];
            }
            chat::Direction::Around => {
                self.focusing = false;
                self.divider_waits = false;
            }
            chat::Direction::Kept => {
                self.focusing = false;
                self.divider_waits = true;
                // Should the newest page not reach the last read message, the
                // messages around it are still to be asked for.
                if let Some((_, asked)) = &mut self.read_marker {
                    *asked = false;
                }
            }
        }
        match history {
            chat::History::Loaded { start, present } => {
                self.state.history_start = start;
                self.state.detached = !present;
            }
            chat::History::Failed => match direction {
                chat::Direction::Earlier => self.state.history_failed = true,
                chat::Direction::Later => self.state.later_failed = true,
                chat::Direction::Around => self.seeking = None,
                chat::Direction::Kept | chat::Direction::Latest => {}
            },
        }
        // What the window shows is said when it comes.
        if matches!(direction, chat::Direction::Around | chat::Direction::Kept) {
            return vec![];
        }
        let mut effects = self.place_unread();
        effects.extend(self.seek());
        effects
    }

    /// The newest messages came. When none after the last read one shows,
    /// as when they were deleted, are of a kind BACKCORD doesn't show or are
    /// hidden as blocked, there's no divider to wait for: the channel
    /// reads like any other once its newest message is in view, as in
    /// Discord's client. A divider that waited for them is placed now, or
    /// without them, from what's kept. A message sought that didn't come with
    /// them is asked for with those around it.
    fn latest_loaded(&mut self, history: chat::History) -> Vec<Effect> {
        let mut effects = vec![];
        // Refused before any showed, the room offers to try again rather
        // than looking as if it loaded for ever.
        if !self.state.room_ready {
            self.state.history_failed = history == chat::History::Failed;
        }
        if std::mem::take(&mut self.divider_waits) {
            if history == chat::History::Failed {
                self.seeking = None;
            } else if let Some(item) = self.seeking.as_ref().map(|seeking| seeking.item.clone()) {
                effects = self.focus(item);
            }
            effects.extend(self.place_unread());
        }
        if history == chat::History::Failed
            || self.state.detached
            || self.focusing
            || self.read_marker.is_none()
        {
            return effects;
        }
        self.read_marker = None;
        effects.extend(self.read_latest());
        effects
    }

    /// Brings the message being sought into view once the timeline has it.
    /// One that isn't there once the messages around it came, as when it
    /// was deleted, is noted; one missing from what was kept may still come
    /// with the newest page.
    pub(super) fn seek(&mut self) -> Vec<Effect> {
        if self.focusing {
            return vec![];
        }
        let Some(mut seeking) = self.seeking.take() else {
            return vec![];
        };
        // A day's messages start at its first from then on, else at the
        // last before it.
        if let Some(since) = seeking.since {
            let messages = &self.state.messages;
            let found = messages
                .iter()
                .find(|message| message.timestamp >= since)
                .or(messages.last());
            let Some(found) = found else {
                return vec![];
            };
            seeking.item.clone_from(&found.item);
        }
        if self
            .state
            .messages
            .iter()
            .any(|message| message.item == seeking.item)
        {
            if seeking.unread {
                self.state.unread_jump += 1;
            } else {
                let count = self.state.jump.as_ref().map_or(0, |(_, count)| count + 1);
                self.state.jump = Some((seeking.item, count));
            }
        } else if !seeking.unread && self.divider_waits {
            self.seeking = Some(seeking);
        } else if !seeking.unread {
            self.state.notice =
                Some("BACKCORD couldn't find that message. It may have been deleted.".into());
        }
        vec![]
    }

    /// Settles where the selected room's new messages start, once its
    /// newest messages came: after the last one read when it opened, as
    /// Discord orders them even unloaded, else after the newest it has, so
    /// that only those coming while it's open are new. A room opened with
    /// nothing unread has no divider, but its replies are new the same way.
    fn place_seen(&mut self) {
        if !self.placing_seen || !self.state.room_ready || self.focusing || self.state.detached {
            return;
        }
        let messages = &self.state.messages;
        let Some(newest) = messages.last() else {
            return;
        };
        self.placing_seen = false;
        let known = self.state.seen.as_deref().is_some_and(|seen| {
            discord::item_order(seen).is_some()
                || messages.iter().any(|message| message.item == seen)
        });
        if !known {
            self.state.seen = Some(newest.item.clone());
        }
    }

    /// The newest message came into view or left it. Once it's read past
    /// the "New" divider, the bar back to the divider goes, and an unread
    /// Discord channel is read.
    pub(super) fn read_latest(&mut self) -> Vec<Effect> {
        if self.state.reading
            && self.state.room_ready
            && !self.state.detached
            && self.read_marker.is_none()
        {
            self.state.caught_up = true;
        }
        self.mark_discord_read()
    }

    /// The "New" divider's message was deleted: it goes above the next one
    /// that isn't this account's, as Discord's client keeps it by the last
    /// read message. It waits where it was while the timeline shows only
    /// what's before it or after it.
    fn keep_divider(&mut self) {
        let Some(first) = self
            .state
            .first_unread
            .as_deref()
            .and_then(discord::item_order)
        else {
            return;
        };
        let (mut before, mut next) = (false, None);
        for message in self.state.messages.iter() {
            match discord::item_order(&message.item) {
                Some(order) if order == first => return,
                Some(order) if order < first => before = true,
                Some(_) if next.is_none() && !message.own => next = Some(message.item.clone()),
                _ => {}
            }
        }
        if before && next.is_some() {
            self.state.first_unread = next;
        }
    }

    /// Puts the "New" divider above the first message after the one last
    /// read when the room was opened, once the timeline has it. Discord's
    /// messages are ordered by their snowflakes, so the divider goes in even
    /// when the last read message is gone; when the timeline has no message
    /// that old, the messages around the last read one load in its place,
    /// as a window, unless they did already. A Matrix room's divider waits
    /// for the message its read receipt is on. The timeline then shows the
    /// divider at its top, once.
    pub(super) fn place_unread(&mut self) -> Vec<Effect> {
        self.place_seen();
        self.keep_divider();
        let Some((marker, asked)) = self.read_marker.take() else {
            return vec![];
        };
        let messages = Arc::clone(&self.state.messages);
        if !self.state.room_ready || messages.is_empty() || self.focusing {
            self.read_marker = Some((marker, asked));
            return vec![];
        }
        let unread = |message: &Arc<ChatMessage>| !message.own;
        // A message asked for since the room opened, as a search result in
        // another channel, keeps the view and the window around it.
        let jumping = self.state.jump.is_some()
            || self.seeking.as_ref().is_some_and(|seeking| !seeking.unread);
        let first = match discord::item_order(&marker) {
            Some(read) => {
                let after = |message: &Arc<ChatMessage>| {
                    discord::item_order(&message.item).is_some_and(|order| order > read)
                };
                let reached = messages.iter().any(|message| {
                    discord::item_order(&message.item).is_some_and(|order| order <= read)
                });
                if !reached && !self.state.history_start && !asked && !jumping {
                    self.read_marker = Some((marker.clone(), true));
                    return self.focus(marker);
                }
                // Past that, the divider goes above the oldest message loaded.
                messages
                    .iter()
                    .position(|message| after(message) && unread(message))
            }
            None => messages
                .iter()
                .position(|message| message.item == marker)
                .and_then(|at| {
                    let next = messages[at + 1..].iter().position(unread)?;
                    Some(at + 1 + next)
                }),
        };
        match first {
            // Messages newer than those kept may be missing. A divider placed
            // now would end what shows, and the view would follow past them.
            Some(_) if self.divider_waits => self.read_marker = Some((marker, asked)),
            Some(first) => {
                self.state.first_unread = Some(messages[first].item.clone());
                if !jumping {
                    self.state.unread_jump += 1;
                }
                // The view leaves the newest message for the divider, or a
                // message asked for; it says so once it's back.
                self.state.reading = false;
            }
            // Not loaded yet, or nothing is unread after all; newer messages
            // may still come with the rest of the timeline.
            None => self.read_marker = Some((marker, asked)),
        }
        vec![]
    }
}

impl AppState {
    /// Whether a conversation offers Jump to Date: a Discord channel, DM or
    /// group with messages that this account can read, or in the preview
    /// any conversation, whose sample messages are all loaded.
    pub fn may_jump_to_date(&self, id: &str) -> bool {
        self.rooms.iter().any(|room| {
            room.id == id
                && room.has_text()
                && !room.locked
                && (room.network == Network::Discord || self.preview)
        })
    }
}
