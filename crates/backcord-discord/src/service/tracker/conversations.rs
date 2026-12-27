//! DMs and groups as the list shows them, with their previews.

use super::*;

impl Tracker {
    /// Adds a DM or group DM from a channel object, learning the users it
    /// carries.
    /// DM by User ID: a bot learns of a DM only as someone writes to it
    /// there, so the DM of `message` lists then, with who wrote it.
    pub(super) fn list_written_dm(&mut self, message: &Value) -> bool {
        let author = &message["author"];
        let Some(channel) = message["channel_id"].as_str() else {
            return false;
        };
        if author["id"].as_str().is_none_or(|id| id == self.me) {
            return false;
        }
        self.put_private(&serde_json::json!({
            "id": channel, "type": 1, "recipients": [author],
            "last_message_id": message["id"],
        }));
        true
    }

    pub(super) fn put_private(&mut self, channel: &Value) {
        let Some(private) = ready::private_channel(channel) else {
            return;
        };
        for user in channel["recipients"].as_array().into_iter().flatten() {
            self.learn_user(user);
        }
        self.private.retain(|known| known.id != private.id);
        self.private.push(private);
        self.people_sets = std::sync::OnceLock::new();
    }

    /// Whether the snapshot shows `user`'s presence: the DM list shows the
    /// person of each one-to-one DM, and the friends list each friend.
    pub(super) fn shows_presence(&self, user: Option<&str>) -> bool {
        user.is_some_and(|user| self.people_sets().shown.contains(user))
    }

    /// Whether `user` is in a DM or group DM with this account.
    pub(super) fn in_private(&self, user: &str) -> bool {
        self.people_sets().in_private.contains(user)
    }

    /// Message requests whose latest message is neither known nor asked
    /// for, which count as asked for now. Previews of what's no longer a
    /// request go.
    pub(in crate::service) fn previews_wanted(&mut self) -> Vec<String> {
        let requests: HashSet<&str> = self
            .private
            .iter()
            .filter(|private| private.request)
            .map(|private| private.id.as_str())
            .collect();
        // With Message Peek off, a DM's goes, and that it was asked for with
        // it: turned on again, its message is asked for again.
        if !crate::peek::on() {
            self.previews.retain(|id, _| requests.contains(id.as_str()));
            self.previews_asked
                .retain(|id| requests.contains(id.as_str()));
        }
        let wanted: Vec<String> = requests
            .into_iter()
            .filter(|id| !self.previews.contains_key(*id) && !self.previews_asked.contains(*id))
            .map(str::to_owned)
            .collect();
        self.previews_asked.extend(wanted.iter().cloned());
        wanted
    }

    /// With Message Peek on, the latest DMs, of the first
    /// [`crate::peek::ASKED`] the list shows, whose latest message is
    /// neither known nor asked for: they count as asked for now.
    pub(in crate::service) fn peeks_wanted(&mut self) -> Vec<String> {
        if !crate::peek::on() {
            return Vec::new();
        }
        let mut latest: Vec<(u64, &str)> = self
            .private
            .iter()
            .filter(|private| !private.request)
            .map(|private| (self.unreads.last_message(&private.id), private.id.as_str()))
            .filter(|(last, _)| *last > 0)
            .collect();
        latest.sort_unstable_by_key(|(last, _)| std::cmp::Reverse(*last));
        let wanted: Vec<String> = latest
            .into_iter()
            .take(crate::peek::ASKED)
            .filter(|(_, id)| {
                !self.previews.contains_key(*id) && !self.previews_asked.contains(*id)
            })
            .map(|(_, id)| id.to_owned())
            .collect();
        self.previews_asked.extend(wanted.iter().cloned());
        wanted
    }

    /// Takes in Discord's supplemental data for message requests,
    /// `[{channel_id, message_preview}]`; returns whether a preview changed.
    pub(in crate::service) fn put_previews(&mut self, found: &Value) -> bool {
        let mut changed = false;
        for entry in found.as_array().into_iter().flatten() {
            if let Some(message) = crate::message::parse(&entry["message_preview"]) {
                changed |= self.preview(&message);
            }
        }
        changed
    }

    /// Keeps a message in a message request as its preview, or with
    /// Message Peek on in any DM, unless a newer one is; returns whether
    /// the preview changed.
    pub(in crate::service) fn preview(&mut self, message: &Message) -> bool {
        self.keep_preview(message, false)
    }

    /// [`Self::preview`] of a message edited: where none is known, only the
    /// channel's latest is kept, as an older one says nothing of the latest.
    pub(in crate::service) fn preview_edited(&mut self, message: &Message) -> bool {
        self.keep_preview(message, true)
    }

    fn keep_preview(&mut self, message: &Message, edited: bool) -> bool {
        let channel = &message.channel_id;
        let peeking = crate::peek::on();
        let Some(private) = self.private.iter().find(|private| private.id == *channel) else {
            return false;
        };
        let request = private.request;
        // Streaks: a day this account or the other person wrote here.
        if !private.group
            && !request
            && let [person] = private.recipients.as_slice()
        {
            crate::people_plus::saw_dm(
                person,
                crate::message::snowflake_ms(&message.id),
                message.author_id == self.me,
            );
        }
        if !request && !peeking {
            return false;
        }
        let id = message.id.parse::<u64>().ok();
        let older = match self.previews.get(channel) {
            Some(known) => known.id.parse::<u64>().ok() > id,
            None => edited && Some(self.unreads.last_message(channel)) > id,
        };
        if older {
            return false;
        }
        // A peek is cut: its spoilers are hidden while they're whole.
        let hidden = (!request).then(|| crate::message::hide_spoilers(&message.content));
        let content = hidden.as_deref().unwrap_or(&message.content);
        let text = self
            .names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .render(None, content);
        let preview = Preview {
            id: message.id.clone(),
            // A peek shows one line: the rest isn't kept.
            text: if request {
                text
            } else {
                crate::peek::kept(text)
            },
            emoji: crate::message::custom_emoji(content)
                .into_iter()
                .map(|emoji| (emoji.name, emoji.id, emoji.animated))
                .collect(),
            files: message.attachments.len(),
            own: message.author_id == self.me,
        };
        self.previews.insert(channel.clone(), preview.clone()) != Some(preview)
    }

    /// A message request's preview was deleted: it's asked for again.
    pub(in crate::service) fn unpreview(&mut self, channel: &str, id: &str) -> bool {
        if !self
            .previews
            .get(channel)
            .is_some_and(|known| known.id == id)
        {
            return false;
        }
        self.previews.remove(channel);
        self.previews_asked.remove(channel);
        true
    }

    /// Someone no longer a friend, in no server this account shares with
    /// them as far as it knows: Discord says nothing more of whether
    /// they're around, and their DM would show them online for good.
    pub(super) fn forget_unheard_presence(&mut self, user: &str) {
        let heard = {
            let names = self.read_names();
            self.servers
                .iter()
                .any(|server| names.knows_member(&server.id, user))
        };
        if !heard && self.presences.remove(user).is_some() {
            crate::platforms::set(user, crate::platforms::Clients::default());
        }
    }

    /// DMs and group DMs, the latest conversation first. Each one the
    /// last snapshot gave the same is shared with it.
    pub(super) fn conversations(
        &self,
        names: &Names,
        kept: &mut HashMap<String, (u64, Arc<Conversation>)>,
    ) -> Vec<Arc<Conversation>> {
        let mut private: Vec<&Private> = self.private.iter().collect();
        // Discord orders by the newest message, or when the DM opened.
        private.sort_by_cached_key(|private| {
            let opened = private.id.parse().unwrap_or_default();
            std::cmp::Reverse(self.unreads.last_message(&private.id).max(opened))
        });
        let now = now_ms();
        let conversations: Vec<_> = private
            .into_iter()
            .map(|private| {
                let marks = self.unreads.private_marks_at(&private.id, now);
                let inputs = self.conversation_inputs(private, marks, names);
                let made = || Arc::new(self.conversation(private, marks, names));
                match kept.get_mut(private.id.as_str()) {
                    Some((last, conversation)) if *last == inputs => conversation.clone(),
                    Some(slot) => {
                        *slot = (inputs, made());
                        slot.1.clone()
                    }
                    None => {
                        let conversation = made();
                        kept.insert(private.id.clone(), (inputs, conversation.clone()));
                        conversation
                    }
                }
            })
            .collect();
        // Each DM closed leaves one more kept than listed.
        if kept.len() > conversations.len() {
            let open: HashSet<&str> = self.private.iter().map(|private| &*private.id).collect();
            kept.retain(|id, _| open.contains(id.as_str()));
        }
        conversations
    }

    /// A fingerprint of all [`Self::conversation`] reads, found as it
    /// finds them, so the names it uses stay remembered.
    fn conversation_inputs(&self, private: &Private, marks: Marks, names: &Names) -> u64 {
        let mut hasher = DefaultHasher::new();
        (private, marks).hash(&mut hasher);
        self.unreads.behind(PRIVATE, &private.id).hash(&mut hasher);
        // Local avatars (User PFP, Edit Users) change only these counters.
        (crate::people_plus::generation(), crate::larp::generation()).hash(&mut hasher);
        for user in &private.recipients {
            names.user_name(user).hash(&mut hasher);
        }
        if let Some(user) = private.recipients.first() {
            (
                names.avatar_hash(user),
                self.nicknames.get(user),
                self.presences.get(user),
            )
                .hash(&mut hasher);
            (
                names.server_tag(user),
                names.decoration_sku(None, user),
                names.plate(None, user),
                names.style(None, user),
                names.is_official(user),
            )
                .hash(&mut hasher);
        }
        let ringing = self.calls.get(&private.id);
        ringing.is_some().hash(&mut hasher);
        self.unreads.last_message(&private.id).hash(&mut hasher);
        for user in ringing.into_iter().flatten() {
            (
                user,
                names.user_name(user),
                names.avatar_hash(user),
                names.decoration_sku(None, user),
            )
                .hash(&mut hasher);
        }
        if private.request || crate::peek::on() {
            self.previews.get(&private.id).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// A DM or group DM as the DM list shows it.
    fn conversation(&self, private: &Private, marks: Marks, names: &Names) -> Conversation {
        let (muted, unread, mentions, last_read) = marks;
        let name = |user: &String| names.user_name(user).unwrap_or("Discord user");
        // A friend's DM goes by the nickname this account gave them.
        let nickname = |user: &String| {
            crate::local_names::of(user).or_else(|| self.nicknames.get(user).map(String::as_str))
        };
        let title = match (&private.name, private.recipients.as_slice()) {
            (Some(name), _) => name.clone(),
            (None, []) if private.group => "Unnamed group".into(),
            (None, recipients) if private.group => {
                recipients.iter().map(name).collect::<Vec<_>>().join(", ")
            }
            (None, [user, ..]) => nickname(user).unwrap_or_else(|| name(user)).to_owned(),
            (None, []) => "Discord user".into(),
        };
        let avatar = if private.group {
            private.icon.clone()
        } else {
            private
                .recipients
                .first()
                .map(|user| names.avatar(None, user))
        };
        let call = self.calls.contains_key(&private.id);
        let known = (!private.group)
            .then(|| private.recipients.first())
            .flatten()
            .and_then(|user| self.presences.get(user));
        let ringing = self
            .calls
            .get(&private.id)
            .into_iter()
            .flatten()
            .map(|user| VoiceMember {
                user_id: user.clone(),
                name: {
                    if let Some(username) = names.username(user) {
                        crate::voice_names::remember(user, username);
                    }
                    name(user).to_owned()
                },
                avatar: names.avatar(None, user),
                decoration: names.decoration(None, user),
                muted: false,
                deafened: false,
                server_muted: false,
                server_deafened: false,
                streaming: false,
                video: false,
                suppressed: false,
                requested_to_speak: None,
                elsewhere: false,
                session: None,
                tag: names.server_tag(user).cloned(),
                style: names.style(None, user),
                color: None,
            })
            .collect();
        let preview = (private.request || crate::peek::on())
            .then(|| self.previews.get(&private.id).cloned())
            .flatten();
        Conversation {
            id: private.id.clone(),
            name: title,
            avatar,
            decoration: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.decoration(None, user)),
            nameplate: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.nameplate(None, user)),
            style: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.style(None, user)),
            tag: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.server_tag(user).cloned()),
            official: !private.group
                && private
                    .recipients
                    .first()
                    .is_some_and(|user| names.is_official(user)),
            empty: !private.group
                && !private.request
                && self.unreads.last_message(&private.id) == 0,
            group: private.group,
            people: private.recipients.len() + 1,
            recipients: if private.group {
                private.recipients.clone()
            } else {
                Vec::new()
            },
            owner: private.owner.clone(),
            request: private.request,
            spam: private.spam,
            person: (!private.group)
                .then(|| private.recipients.first().cloned())
                .flatten(),
            unread: unread && !private.spam,
            mentions: if private.request { 0 } else { mentions },
            last_read,
            last_message: self.unreads.last_message(&private.id),
            muted,
            behind: muted && !private.spam && self.unreads.behind(PRIVATE, &private.id),
            call,
            ringing,
            presence: known.map(|known| known.presence),
            activity: known.and_then(|known| known.activity.clone()),
            activities: known
                .map(|known| known.activities.clone())
                .unwrap_or_default(),
            preview,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Leaving a group while its call goes on: no CALL_DELETE comes, and
    /// its people used to stay in voice for good.
    #[test]
    fn a_group_left_takes_its_call_along() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [{"id": "20", "type": 3, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::CallCreate,
            &json!({"channel_id": "20", "ringing": ["1"], "voice_states": [
                {"user_id": "2", "channel_id": "20", "session_id": "s"},
            ]}),
        );
        assert_eq!(tracker.snapshot().voice["20"].len(), 1);
        tracker.apply(&Event::ChannelDelete, &json!({"id": "20", "type": 3}));
        assert!(tracker.snapshot().voice.is_empty());
        assert!(tracker.calls.is_empty());
    }

    /// Closing a DM during its call doesn't end the call: with this
    /// account's voice state forgotten, leaving told Discord nothing, and it
    /// stayed in the call for the others.
    #[test]
    fn a_dm_closed_during_its_call_can_still_be_left() {
        let ready = json!({
            "session_id": "mine",
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let call = |session: &str| {
            json!({"channel_id": "20", "ringing": [], "voice_states": [
                {"user_id": "1", "channel_id": "20", "session_id": session},
                {"user_id": "2", "channel_id": "20", "session_id": "hers"},
            ]})
        };
        let closed = json!({"id": "20", "type": 1});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(&Event::CallCreate, &call("mine"));
        tracker.apply(&Event::ChannelDelete, &closed);
        assert!(tracker.private.is_empty());
        assert!(
            tracker.in_voice_here(PRIVATE),
            "leaving still tells Discord"
        );
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"user_id": "1", "channel_id": null, "session_id": "mine"}),
        );
        assert!(!tracker.in_voice_here(PRIVATE));
        // In the call on another client, nothing here is left to end.
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(&Event::CallCreate, &call("other"));
        tracker.apply(&Event::ChannelDelete, &closed);
        assert!(tracker.voice.is_empty() && tracker.calls.is_empty());
    }

    /// DM by User ID: a bot's DM lists once someone writes in it, not for
    /// what the bot itself wrote.
    #[test]
    fn a_dm_written_to_a_bot_lists_with_who_wrote() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "bot"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |author: &str| {
            json!({"id": "900", "channel_id": "50", "content": "hi",
                   "author": {"id": author, "username": "ann", "global_name": "Ann"}})
        };
        assert!(!tracker.list_written_dm(&said("1")), "its own message");
        assert!(tracker.snapshot().conversations.is_empty());
        assert!(tracker.list_written_dm(&said("2")));
        let snapshot = tracker.snapshot();
        let dm = &snapshot.conversations[0];
        assert_eq!((dm.id.as_str(), dm.group), ("50", false));
        assert_eq!(dm.person.as_deref(), Some("2"));
        assert_eq!(dm.name, "Ann");
        // Listed, the next message there only moves it up.
        assert!(tracker.apply(&Event::MessageCreate, &said("2")));
        assert_eq!(tracker.snapshot().conversations.len(), 1);
    }

    #[test]
    fn tracks_dm_calls_and_whom_they_ring() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann", "avatar": "abc"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::CallCreate,
            &json!({"channel_id": "20", "message_id": "30", "region": "rotterdam",
            "ringing": ["1"], "voice_states": [
                {"user_id": "2", "channel_id": "20", "session_id": "s", "self_mute": true},
            ]}),
        );
        let snapshot = tracker.snapshot();
        let call = &snapshot.voice["20"];
        assert_eq!((call[0].name.as_str(), call[0].muted), ("Ann", true));
        assert!(call[0].avatar.ends_with("/avatars/2/abc.webp?size=128"));
        let ringing: Vec<_> = snapshot.conversations[0]
            .ringing
            .iter()
            .map(|person| (person.user_id.as_str(), person.name.as_str()))
            .collect();
        assert_eq!(ringing, [("1", "me")]);

        // Answering: this account joins, without a server, and stops ringing.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"user_id": "1", "channel_id": "20", "session_id": "mine"}),
        );
        tracker.apply(
            &Event::CallUpdate,
            &json!({"channel_id": "20", "message_id": "30", "ringing": []}),
        );
        assert_eq!(tracker.voice_channel(PRIVATE), Some("20"));
        assert_eq!(tracker.voice_session(PRIVATE), Some("mine"));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.voice["20"].len(), 2);
        assert!(snapshot.conversations[0].ringing.is_empty());

        tracker.apply(&Event::CallDelete, &json!({"channel_id": "20"}));
        assert!(tracker.snapshot().voice.is_empty());
    }

    #[test]
    fn a_dm_nobody_wrote_in_offers_a_wave_and_marks_discords_own_account() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [
                {"id": "2", "username": "ann"},
                {"id": "3", "username": "discord", "system": true},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"]},
                {"id": "21", "type": 1, "recipient_ids": ["3"], "last_message_id": "500"},
                {"id": "22", "type": 3, "recipient_ids": ["2", "3"]},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let snapshot = tracker.snapshot();
        let dm = |id: &str| {
            snapshot
                .conversations
                .iter()
                .find(|dm| dm.id == id)
                .unwrap()
        };
        assert!(dm("20").empty && !dm("20").official);
        assert!(!dm("21").empty && dm("21").official);
        assert!(!dm("22").empty, "a group DM is never offered a wave");
    }

    #[test]
    fn a_group_update_without_its_people_keeps_them() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "bob"}],
            "private_channels": [{"id": "22", "type": 3, "recipient_ids": ["2", "3"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let update = json!({"id": "22", "type": 3, "name": "Plans"});
        assert!(tracker.apply(&Event::ChannelUpdate, &update));
        assert_eq!(tracker.private[0].name.as_deref(), Some("Plans"));
        assert_eq!(tracker.private[0].recipients, ["2", "3"]);
        // One that says who's in it is taken at its word.
        let update = json!({"id": "22", "type": 3, "recipients": [{"id": "2", "username": "ann"}]});
        assert!(tracker.apply(&Event::ChannelUpdate, &update));
        assert_eq!(tracker.private[0].recipients, ["2"]);
    }

    #[test]
    fn lists_dms_newest_first_with_unreads() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [
                {"id": "2", "username": "ann", "global_name": "Ann", "avatar": "abc"},
                {"id": "3", "username": "bob"},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "500"},
                {"id": "21", "type": 3, "recipient_ids": ["2", "3"], "last_message_id": "600"},
                {"id": "22", "type": 3, "name": "Plans", "icon": "def", "recipient_ids": ["3"]},
                {"id": "23", "type": 1, "recipient_ids": ["3"], "is_message_request": true},
            ],
            "read_state": {"entries": [{"id": "21", "last_message_id": "550", "mention_count": 1}]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let listed = |tracker: &mut Tracker| -> Vec<(String, bool, u64)> {
            tracker
                .snapshot()
                .conversations
                .into_iter()
                .filter(|dm| !dm.request)
                .map(|dm| (dm.name.clone(), dm.unread, dm.mentions))
                .collect()
        };
        assert_eq!(
            listed(&mut tracker),
            [
                ("Ann, bob".into(), true, 1),
                ("Ann".into(), false, 0),
                ("Plans".into(), false, 0),
            ],
            "a DM without a read state is read"
        );
        let snapshot = tracker.snapshot();
        let dm = |id: &str| {
            snapshot
                .conversations
                .iter()
                .find(|dm| dm.id == id)
                .unwrap()
        };
        let ann = dm("20");
        assert!(!ann.group && ann.people == 2);
        assert!(
            ann.avatar
                .as_deref()
                .unwrap()
                .ends_with("/avatars/2/abc.webp?size=128")
        );
        assert!(
            dm("22")
                .avatar
                .as_deref()
                .unwrap()
                .contains("/channel-icons/22/def.webp")
        );
        assert_eq!(dm("21").avatar, None);

        // Ann writes: her DM comes first, and each message counts.
        let message = |id: &str| json!({"id": id, "channel_id": "20", "author": {"id": "2"}});
        assert!(tracker.apply(&Event::MessageCreate, &message("700")));
        tracker.apply(&Event::MessageCreate, &message("701"));
        assert_eq!(listed(&mut tracker)[0], ("Ann".into(), true, 2));
        assert_eq!(
            tracker.unreads.mark_read(PRIVATE, "20").as_deref(),
            Some("701")
        );
        assert_eq!(listed(&mut tracker)[0], ("Ann".into(), false, 0));

        // A muted DM shows nothing.
        tracker.apply(
            &Event::UserGuildSettingsUpdate,
            &json!({"guild_id": null, "channel_overrides": [{"channel_id": "20", "muted": true}]}),
        );
        tracker.apply(&Event::MessageCreate, &message("702"));
        assert_eq!(listed(&mut tracker)[0], ("Ann".into(), false, 0));

        // DMs open, close and change their people.
        tracker.apply(
            &Event::ChannelCreate,
            &json!({"id": "800", "type": 1, "recipients": [{"id": "4", "username": "cat"}]}),
        );
        assert_eq!(listed(&mut tracker)[0].0, "cat");
        tracker.apply(&Event::ChannelDelete, &json!({"id": "800", "type": 1}));
        tracker.apply(
            &Event::ChannelRecipientAdd,
            &json!({"channel_id": "22", "user": {"id": "4", "username": "cat"}}),
        );
        tracker.apply(
            &Event::ChannelRecipientRemove,
            &json!({"channel_id": "22", "user": {"id": "3"}}),
        );
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "4"}, "status": "idle", "activities": []}),
        );
        let members: Vec<_> = tracker
            .group_members("22")
            .unwrap()
            .into_iter()
            .map(|member| (member.name, member.group, member.presence))
            .collect();
        assert_eq!(
            members,
            [
                ("cat".into(), "Members — 2".into(), Presence::Idle),
                // MemberLists gives this account its own presence.
                ("me".into(), "Members — 2".into(), Presence::Offline),
            ]
        );
        assert!(
            tracker.group_members("20").is_none(),
            "a DM lists no members"
        );
        assert_eq!(
            tracker.snapshot().conversations.len(),
            4,
            "with the request"
        );
    }

    #[test]
    fn message_requests_wait_to_be_answered() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "spam"}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "is_message_request": true},
                {"id": "21", "type": 1, "recipient_ids": ["3"], "is_message_request": true, "is_spam": true},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        for (id, channel, author) in [("500", "20", "2"), ("501", "21", "3")] {
            tracker.apply(
                &Event::MessageCreate,
                &json!({"id": id, "channel_id": channel, "author": {"id": author}}),
            );
        }
        let listed: Vec<_> = tracker
            .snapshot()
            .conversations
            .into_iter()
            .map(|dm| (dm.name.clone(), dm.request, dm.spam, dm.unread, dm.mentions))
            .collect();
        assert_eq!(
            listed,
            [
                ("spam".into(), true, true, false, 0),
                ("ann".into(), true, false, true, 0)
            ],
            "requests count no mentions, and spam isn't unread"
        );

        // Each request is asked for its message once, and shows the newest
        // it knows; a deleted one is asked for again.
        let mut wanted = tracker.previews_wanted();
        wanted.sort();
        assert_eq!(wanted, ["20", "21"]);
        assert!(tracker.previews_wanted().is_empty());
        let message = |id: &str, content: &str| {
            crate::message::parse(&json!({
                "id": id, "channel_id": "20", "content": content,
                "author": {"id": "2", "username": "ann"},
            }))
            .unwrap()
        };
        assert!(tracker.preview(&message("502", "Later")));
        assert!(
            tracker.put_previews(&json!([{"channel_id": "20", "message_preview": {
                "id": "503", "channel_id": "20", "content": "Latest", "author": {"id": "2"},
            }}]))
        );
        assert!(
            !tracker.preview(&message("500", "Hello")),
            "an older message stays out"
        );
        let previewed = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let dm = snapshot
                .conversations
                .iter()
                .find(|dm| dm.id == "20")
                .unwrap();
            dm.preview.as_ref().map(|preview| preview.text.clone())
        };
        assert_eq!(previewed(&mut tracker).as_deref(), Some("Latest"));
        assert!(tracker.unpreview("20", "503"));
        assert_eq!(previewed(&mut tracker), None);
        assert_eq!(tracker.previews_wanted(), ["20"]);
        assert!(tracker.preview(&message("504", "Again")));

        // Accepting makes it a DM; ignoring removes it.
        tracker.apply(
            &Event::ChannelUpdate,
            &json!({"id": "20", "type": 1, "recipient_ids": ["2"], "is_message_request": false}),
        );
        tracker.apply(&Event::ChannelDelete, &json!({"id": "21", "type": 1}));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.conversations.len(), 1);
        assert!(!snapshot.conversations[0].request);
        assert_eq!(snapshot.conversations[0].mentions, 1);
        assert_eq!(
            snapshot.conversations[0].preview, None,
            "a DM shows no request's message"
        );
        assert!(tracker.previews_wanted().is_empty());
        assert!(!tracker.preview(&message("505", "Hi")));

        // Message Peek keeps any DM's latest message, short, saying whose
        // it is, and asks for the latest DMs' with none known, once.
        crate::peek::set_on(true);
        tracker.apply(
            &Event::ChannelCreate,
            &json!({"id": "30", "type": 1, "last_message_id": "600",
                    "recipients": [{"id": "5", "username": "bo"}]}),
        );
        assert_eq!(
            tracker.peeks_wanted(),
            ["30", "20"],
            "what 20 showed as a request went as it was accepted"
        );
        assert!(tracker.peeks_wanted().is_empty());
        let peek = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let dm = snapshot.conversations.iter().find(|dm| dm.id == "20");
            dm.and_then(|dm| dm.preview.clone())
        };
        assert!(tracker.preview(&message("506", &"long ".repeat(60))));
        let own = crate::message::parse(&json!({
            "id": "507", "channel_id": "20", "content": "Mine",
            "author": {"id": tracker.me.clone(), "username": "me"},
        }))
        .unwrap();
        assert!(tracker.preview(&own));
        let preview = peek(&mut tracker).unwrap();
        assert_eq!((preview.text.as_str(), preview.own), ("Mine", true));
        assert!(tracker.preview(&message("508", &"long ".repeat(60))));
        let preview = peek(&mut tracker).unwrap();
        assert!(!preview.own);
        assert_eq!(preview.text.chars().count(), crate::peek::KEPT + 1);
        // A spoiler that ends past the cut stays hidden.
        let spoiler = format!("So: ||he did it {}|| wow", "long ".repeat(60));
        assert!(tracker.preview(&message("509", &spoiler)));
        assert_eq!(peek(&mut tracker).unwrap().text, "So: (spoiler) wow");
        crate::peek::set_on(false);
        assert_eq!(peek(&mut tracker), None);

        // Off, what was kept goes; on again, it's asked for again.
        assert!(tracker.previews_wanted().is_empty());
        crate::peek::set_on(true);
        assert_eq!(tracker.peeks_wanted(), ["30", "20"]);
        crate::peek::set_on(false);
    }

    #[test]
    fn an_older_message_edited_is_no_dms_latest() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "600"},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let message = |id: &str, content: &str| {
            crate::message::parse(&json!({
                "id": id, "channel_id": "20", "content": content,
                "author": {"id": "2", "username": "ann"},
            }))
            .unwrap()
        };
        crate::peek::set_on(true);
        assert!(!tracker.preview_edited(&message("500", "An old one, edited")));
        assert!(tracker.preview_edited(&message("600", "The latest, edited")));
        assert!(!tracker.preview_edited(&message("500", "Edited again")));
        // The latest deleted: the one before it, asked of Discord, is kept
        // though the channel's last id is newer.
        assert!(tracker.unpreview("20", "600"));
        assert!(tracker.put_previews(&json!([{"message_preview": {
            "id": "500", "channel_id": "20", "content": "Hello", "author": {"id": "2"},
        }}])));
        crate::peek::set_on(false);
    }

    #[test]
    fn snapshots_share_the_dms_and_lists_that_stay_the_same() {
        let ready = json!({
            "user": {"id": "1"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "bob"}],
            "relationships": [{"id": "2", "type": 1}, {"id": "3", "type": 1}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"]},
                {"id": "30", "type": 1, "recipient_ids": ["3"]},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let dm = |snapshot: &Snapshot, id: &str| {
            let found = snapshot.conversations.iter().find(|dm| dm.id == id);
            found.unwrap().clone()
        };
        let first = tracker.snapshot();
        let same = tracker.snapshot();
        assert!(Arc::ptr_eq(&dm(&first, "20"), &dm(&same, "20")));
        assert!(Arc::ptr_eq(&dm(&first, "30"), &dm(&same, "30")));
        assert!(Arc::ptr_eq(&first.friends, &same.friends));
        assert!(Arc::ptr_eq(&first.friend_list, &same.friend_list));
        assert!(Arc::ptr_eq(&first.friend_requests, &same.friend_requests));

        // Bob going idle changes his DM and the friends list, nothing else.
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "3"}, "status": "idle", "activities": []}),
        );
        let idle = tracker.snapshot();
        assert_eq!(dm(&idle, "30").presence, Some(Presence::Idle));
        assert!(!Arc::ptr_eq(&dm(&first, "30"), &dm(&idle, "30")));
        assert!(!Arc::ptr_eq(&first.friend_list, &idle.friend_list));
        assert!(Arc::ptr_eq(&dm(&first, "20"), &dm(&idle, "20")));
        assert!(Arc::ptr_eq(&first.friends, &idle.friends));

        // A message from Ann marks her DM unread, and only hers.
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": "900", "channel_id": "20", "author": {"id": "2"}}),
        );
        let unread = tracker.snapshot();
        assert!(dm(&unread, "20").unread);
        assert!(!dm(&idle, "20").unread, "published ones don't change");
        assert!(Arc::ptr_eq(&dm(&idle, "30"), &dm(&unread, "30")));
        assert!(Arc::ptr_eq(&idle.friend_list, &unread.friend_list));

        // A DM closed is forgotten.
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "30", "type": 1, "recipient_ids": ["3"]}),
        );
        assert_eq!(tracker.snapshot().conversations.len(), 1);
        assert_eq!(tracker.kept.conversations.len(), 1);
    }

    /// Muted, a channel and a DM show nothing unread but say there is
    /// something to read, until it's read.
    #[test]
    fn a_muted_place_says_it_has_something_to_read() {
        let ready = json!({
            "user": {"id": "1"},
            "users": [{"id": "2", "username": "ann"}],
            "guilds": [{"id": "10", "properties": {"name": "One"},
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0,
                              "last_message_id": "800"}]}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "800"},
            ],
            "read_state": {"entries": [
                {"id": "11", "last_message_id": "700", "mention_count": 0},
                {"id": "20", "last_message_id": "700", "mention_count": 1},
            ]},
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "channel_overrides": [{"channel_id": "11", "muted": true}]},
                {"guild_id": null, "channel_overrides": [{"channel_id": "20", "muted": true}]},
            ]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let marks = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let channel = snapshot.servers[0].text_channels().next().unwrap().marks;
            let dm = &snapshot.conversations[0];
            [(channel.unread, channel.behind), (dm.unread, dm.behind)]
        };
        assert_eq!(marks(&mut tracker), [(false, true); 2]);
        for channel in ["11", "20"] {
            tracker.apply(
                &Event::MessageAck,
                &json!({"channel_id": channel, "message_id": "800", "mention_count": 0}),
            );
        }
        assert_eq!(marks(&mut tracker), [(false, false); 2]);
    }

    #[test]
    fn a_voice_channels_chat_is_unread_as_a_text_channel_is() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "One"},
                "channels": [{"id": "11", "name": "Lounge", "type": 2, "position": 0,
                              "last_message_id": "800"}]}],
            "read_state": {"entries": [{"id": "11", "last_message_id": "700", "mention_count": 1}]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let marks = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let voice = snapshot.servers[0].voice_channels().next().unwrap().marks;
            (voice.unread, voice.mentions, voice.last_read)
        };
        assert_eq!(marks(&mut tracker), (true, 1, 700));
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": "900", "channel_id": "11", "guild_id": "10",
                    "author": {"id": "2"}, "mentions": [{"id": "1"}]}),
        );
        assert_eq!(marks(&mut tracker), (true, 2, 700));
        tracker.apply(
            &Event::MessageAck,
            &json!({"channel_id": "11", "message_id": "900", "mention_count": 0}),
        );
        assert_eq!(marks(&mut tracker), (false, 0, 900));
    }
}
