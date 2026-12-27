//! Who is in voice, where, and this account's own voice session.

use super::*;

/// Whether each of `kept` is still among `servers`, unchanged and in the
/// same order.
fn still_there(kept: &[Arc<Server>], servers: &[Arc<Server>]) -> bool {
    let mut servers = servers.iter();
    kept.iter().all(|kept| {
        servers
            .find(|server| server.id == kept.id)
            .is_some_and(|server| Arc::ptr_eq(kept, server))
    })
}

impl Tracker {
    /// Where a call or stream this account is in went, from a server update
    /// that no join or stream waited for: Discord moved it to another server.
    pub(in crate::service) fn moved(&self, event: &Event, data: &Value) -> Option<Live> {
        // The endpoint is null while Discord is still allocating a server.
        let (token, endpoint) = (data["token"].as_str()?, data["endpoint"].as_str()?);
        match event {
            Event::VoiceServerUpdate => {
                let guild = data["guild_id"].as_str().unwrap_or(PRIVATE);
                let entry = self.voice.get(&(guild.to_owned(), self.me.clone()))?;
                // A DM call's update names its channel instead.
                if (guild == PRIVATE && data["channel_id"] != entry.channel.as_str())
                    || self.elsewhere(entry)
                {
                    return None;
                }
                Some(Live::VoiceMoved {
                    guild: guild.to_owned(),
                    server: VoiceServer {
                        user_id: self.me.clone(),
                        session_id: entry.session.clone()?,
                        token: token.to_owned(),
                        endpoint: endpoint.to_owned(),
                    },
                })
            }
            Event::StreamServerUpdate => {
                let key = data["stream_key"].as_str()?;
                let (guild, _, _) = stream::parse(key)?;
                Some(Live::StreamMoved(StreamServer {
                    stream_key: key.to_owned(),
                    user_id: self.me.clone(),
                    session_id: self.voice_session(guild)?.to_owned(),
                    rtc_server_id: self.streams.get(key)?.clone(),
                    token: token.to_owned(),
                    endpoint: endpoint.to_owned(),
                    dave_key: None,
                }))
            }
            _ => None,
        }
    }

    /// The voice channel this account is in, in `guild`.
    /// The servers that have voice channels.
    /// Whether anyone is in a voice channel of this server.
    pub(in crate::service) fn has_voice(&self, guild: &str) -> bool {
        self.voice.keys().any(|(server, _)| server == guild)
    }

    /// The servers with a call going, each once; no DM's.
    pub(in crate::service) fn busy_servers(&self) -> Vec<String> {
        let mut busy: Vec<String> = self
            .voice
            .keys()
            .map(|(server, _)| server)
            .filter(|server| *server != crate::ready::PRIVATE)
            .cloned()
            .collect();
        busy.sort();
        busy.dedup();
        busy
    }

    /// The voice channel `user` is in, in `guild`.
    pub(in crate::service) fn voice_channel_of(&self, guild: &str, user: &str) -> Option<&str> {
        self.voice
            .get(&(guild.to_owned(), user.to_owned()))
            .map(|entry| entry.channel.as_str())
    }

    pub(in crate::service) fn voice_channel(&self, guild: &str) -> Option<&str> {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .map(|entry| entry.channel.as_str())
    }

    pub(in crate::service) fn voice_session(&self, guild: &str) -> Option<&str> {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .and_then(|entry| entry.session.as_deref())
    }

    /// Whether this account's voice state in `guild` belongs to this
    /// session, so that leaving there ends this session's call rather than
    /// another client's.
    pub(in crate::service) fn in_voice_here(&self, guild: &str) -> bool {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .is_some_and(|entry| !self.elsewhere(entry))
    }

    /// Where this session's call in `guild` is, and whether Discord shows
    /// this account muted, deafened and filming there, by itself.
    pub(in crate::service) fn own_voice(&self, guild: &str) -> Option<(&str, (bool, bool, bool))> {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .filter(|entry| !self.elsewhere(entry))
            .map(|entry| {
                let shown = (entry.muted, entry.deafened, entry.video);
                (entry.channel.as_str(), shown)
            })
    }

    /// Whether Discord shows this session's stream of `key` live.
    pub(in crate::service) fn shares(&self, key: &str) -> bool {
        let Some((guild, channel, _)) = stream::parse(key).filter(|(.., user)| *user == self.me)
        else {
            return false;
        };
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .is_some_and(|entry| {
                entry.streaming && entry.channel == channel && !self.elsewhere(entry)
            })
    }

    /// Notes when a voice channel's session started, or with none that it
    /// ended; returns whether that changed.
    pub(super) fn voice_start(&mut self, channel: &str, started: Option<u64>) -> bool {
        if self.voice_started.get(channel).copied() == started {
            return false;
        }
        let map = Arc::make_mut(&mut self.voice_started);
        match started {
            Some(started) => map.insert(channel.to_owned(), started),
            None => map.remove(channel),
        };
        true
    }

    /// Notes a voice channel's status, or with none or a blank one that it
    /// has none; returns whether that changed.
    /// An Activity started, changed who is in it, or ended, as an embedded
    /// activity instance says; one with nobody in it has ended.
    pub(super) fn activity_instance(&mut self, data: &Value) -> bool {
        activity::note_instance(data);
        let Some((channel, found)) = activity::voice_activity(data) else {
            return false;
        };
        let known = self
            .voice_activities
            .get(&channel)
            .and_then(|list| list.iter().find(|known| known.instance == found.instance));
        if known == Some(&found) || (known.is_none() && found.users.is_empty()) {
            return false;
        }
        let map = Arc::make_mut(&mut self.voice_activities);
        for list in map.values_mut() {
            list.retain(|known| known.instance != found.instance);
        }
        if !found.users.is_empty() {
            map.entry(channel).or_default().push(found);
        }
        map.retain(|_, list| !list.is_empty());
        true
    }

    pub(super) fn voice_status_set(&mut self, channel: &str, status: Option<&str>) -> bool {
        let status = status.map(str::trim).filter(|status| !status.is_empty());
        if self.voice_status.get(channel).map(|known| &**known) == status {
            return false;
        }
        let map = Arc::make_mut(&mut self.voice_status);
        match status {
            Some(status) => map.insert(channel.to_owned(), Arc::from(status)),
            None => map.remove(channel),
        };
        true
    }

    /// Whether a voice state of this account is another client's.
    pub(super) fn elsewhere(&self, entry: &VoiceEntry) -> bool {
        self.session.is_some() && entry.session.is_some() && entry.session != self.session
    }

    /// The server of this account's call, on this client, and those in its
    /// channel whose member BACKCORD doesn't know there, which would tell
    /// whether they're bots ([`crate::message::known_bot`]).
    pub(in crate::service) fn unknown_in_call(&self) -> Option<(String, Vec<String>)> {
        let (guild, channel) = self.voice.iter().find_map(|((guild, user), entry)| {
            (*user == self.me && guild != PRIVATE && !self.elsewhere(entry))
                .then(|| (guild.clone(), entry.channel.clone()))
        })?;
        let names = self.read_names();
        let unknown: Vec<String> = self
            .voice
            .iter()
            .filter(|((server, user), entry)| {
                *server == guild
                    && entry.channel == channel
                    && *user != self.me
                    && !names.knows_member(server, user)
            })
            .map(|((_, user), _)| user.clone())
            .collect();
        (!unknown.is_empty()).then_some((guild, unknown))
    }

    /// [`Self::voice`] to change, counted so the next snapshot makes its
    /// people in voice again.
    pub(super) fn voice_mut(&mut self) -> &mut HashMap<(String, String), VoiceEntry> {
        self.voice_generation += 1;
        &mut self.voice
    }

    /// Who is in each voice channel, as [`Snapshot::voice`]: the last
    /// snapshot's map while nothing it was made from changed, which is what
    /// most snapshots find. Each person's name is looked up again either
    /// way, which keeps them remembered (see [`Names`]) and tells a name
    /// learned or given locally since, which changes no counter.
    pub(super) fn voice_map(&self, names: &Names) -> Option<VoiceKept> {
        let edits = crate::localedit::version();
        // Only the servers someone is in voice in: a nickname changed in
        // another rebuilds nothing.
        let version = names.version_over(self.voice.keys().map(|(guild, _)| guild.as_str()));
        if let Some(kept) = &self.voice_kept
            && kept.generation == self.voice_generation
            && kept.names == version
            && kept.edits == edits
            && kept.of == self.servers.len()
            && still_there(&kept.servers, &self.servers)
            && self.voice_names(names).eq(kept.shown.iter().copied())
        {
            return None;
        }
        let mut voice: HashMap<String, Vec<VoiceMember>> = HashMap::new();
        let busy: HashSet<&str> = self.voice.keys().map(|(guild, _)| guild.as_str()).collect();
        let servers: Vec<Arc<Server>> = self
            .servers
            .iter()
            .filter(|server| busy.contains(server.id.as_str()))
            .cloned()
            .collect();
        // Each server found once, not searched for each member in voice.
        let by_id: HashMap<&str, &Arc<Server>> = servers
            .iter()
            .map(|server| (server.id.as_str(), server))
            .collect();
        let mut usernames = Vec::new();
        for ((guild, user), entry) in &self.voice {
            voice
                .entry(entry.channel.clone())
                .or_default()
                .push(VoiceMember {
                    user_id: user.clone(),
                    name: {
                        if let Some(username) = names.username(user) {
                            usernames.push((user.as_str(), username));
                        }
                        names.name(guild, user).unwrap_or("Discord user").to_owned()
                    },
                    avatar: names.avatar(server(guild), user),
                    decoration: names.decoration(server(guild), user),
                    muted: entry.muted || entry.server_muted,
                    deafened: entry.deafened || entry.server_deafened,
                    server_muted: entry.server_muted,
                    server_deafened: entry.server_deafened,
                    streaming: entry.streaming,
                    video: entry.video,
                    suppressed: entry.suppressed,
                    requested_to_speak: entry.requested,
                    elsewhere: *user == self.me && self.elsewhere(entry),
                    session: entry.session.clone().filter(|_| *user == self.me),
                    tag: names.server_tag(user).cloned(),
                    style: names.style(server(guild), user),
                    color: by_id
                        .get(guild.as_str())
                        .and_then(|server| server.color(names.roles(guild, user))),
                });
        }
        crate::voice_names::remember_all(usernames);
        // Each name lowercased once, not at each comparison.
        for members in voice.values_mut() {
            members
                .sort_by_cached_key(|member| (member.name.to_lowercase(), member.user_id.clone()));
        }
        // Made again the same, as for a voice state sent twice, it stays the
        // last one, which every snapshot after tells by its address.
        let map = match &self.voice_kept {
            Some(kept) if *kept.map == voice => kept.map.clone(),
            _ => voice.into(),
        };
        Some(VoiceKept {
            generation: self.voice_generation,
            names: version,
            edits,
            servers,
            of: self.servers.len(),
            shown: self.voice_names(names).collect(),
            map,
        })
    }

    /// The fingerprints of the name and username of each person in voice, and
    /// the decoration they wear, in the order of [`Self::voice`]; see
    /// [`name_print`]. A new username changes no version, and Voice Narrator
    /// reads it; nor does a decoration learned with someone new, or one worn
    /// only here (Local Decoration).
    pub(super) fn voice_names<'a>(&'a self, names: &'a Names) -> impl Iterator<Item = usize> + 'a {
        self.voice.keys().flat_map(|(guild, user)| {
            [
                name_print(names.name(guild, user)),
                name_print(names.username(user)),
                names
                    .decoration_sku(server(guild), user)
                    .map_or(0, |sku| sku as usize),
            ]
        })
    }

    pub(super) fn voice_state(&mut self, guild: &str, state: &Value) {
        let Some(user) = state["user_id"].as_str() else {
            return;
        };
        // Guilds' voice states carry the member, which tells a bot.
        if guild != PRIVATE && state["member"].is_object() {
            self.learn_member(guild, &state["member"]);
        }
        let key = (guild.to_owned(), user.to_owned());
        match state["channel_id"].as_str() {
            Some(channel) => {
                // Someone is in one server's voice at a time: one seen
                // joining here has left wherever else they were, which a
                // server not subscribed to may never have said.
                // A bot, though, is in a call in each server it's asked to.
                let bot = state["member"]["user"]["bot"].as_bool() == Some(true)
                    || user.parse().is_ok_and(crate::message::known_bot);
                if guild != PRIVATE && !bot {
                    self.voice_mut().retain(|(server, who), _| {
                        who != user || server == guild || server == PRIVATE
                    });
                }
                let flag = |name: &str| state[name].as_bool().unwrap_or(false);
                self.voice_mut().insert(
                    key,
                    VoiceEntry {
                        channel: channel.to_owned(),
                        session: state["session_id"].as_str().map(str::to_owned),
                        muted: flag("self_mute"),
                        deafened: flag("self_deaf"),
                        server_muted: flag("mute"),
                        server_deafened: flag("deaf"),
                        streaming: flag("self_stream"),
                        video: flag("self_video"),
                        suppressed: flag("suppress"),
                        requested: state["request_to_speak_timestamp"]
                            .as_str()
                            .and_then(crate::message::iso_ms),
                    },
                );
            }
            None => {
                self.voice_mut().remove(&key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A stage's live stage comes and goes with STAGE_INSTANCE_CREATE,
    /// _UPDATE and _DELETE, READY's `stage_instances` first; its voice
    /// states say who is in the audience and who asked to speak.
    #[test]
    fn tracks_stages_and_who_may_speak_on_them() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "13", "name": "Town Hall", "type": 13, "position": 0},
            ], "stage_instances": [
                {"id": "90", "guild_id": "10", "channel_id": "13", "topic": "Hello", "privacy_level": 2},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(
            tracker.servers[0]
                .stage("13")
                .map(|stage| stage.topic.as_str()),
            Some("Hello")
        );
        assert!(tracker.servers[0].stage("13").unwrap().event.is_none());
        let stage = json!({"id": "90", "guild_id": "10", "channel_id": "13", "topic": "Q&A",
            "guild_scheduled_event_id": "60"});
        assert!(tracker.apply(&Event::StageInstanceUpdate, &stage));
        assert!(
            !tracker.apply(&Event::StageInstanceUpdate, &stage),
            "the same"
        );
        assert_eq!(tracker.servers[0].stage("13").unwrap().topic, "Q&A");
        assert_eq!(
            tracker.servers[0].stage("13").unwrap().event.as_deref(),
            Some("60")
        );
        assert!(tracker.apply(&Event::StageInstanceDelete, &stage));
        assert!(tracker.servers[0].stage("13").is_none());
        assert!(tracker.apply(&Event::StageInstanceCreate, &stage));
        assert!(tracker.servers[0].stage("13").is_some());

        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "2", "channel_id": "13", "suppress": true,
                "request_to_speak_timestamp": "2026-11-20T08:30:00.000000+00:00"}),
        );
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "13", "suppress": false,
                "request_to_speak_timestamp": null}),
        );
        let snapshot = tracker.snapshot();
        let hall = &snapshot.voice["13"];
        let two = hall.iter().find(|member| member.user_id == "2").unwrap();
        assert!(two.suppressed);
        assert_eq!(two.requested_to_speak, Some(1_795_163_400_000));
        let me = hall.iter().find(|member| member.user_id == "1").unwrap();
        assert!(!me.suppressed && me.requested_to_speak.is_none());
    }

    #[test]
    fn tracks_voice_channels_and_names() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann", "avatar": "abc"}],
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({
                "guilds": [{"id": "10", "voice_states": [
                    {"user_id": "2", "channel_id": "11", "self_mute": true},
                ]}],
                "merged_members": [[{"user_id": "2", "nick": "Annie"}]],
            }),
        );
        let snapshot = tracker.snapshot();
        let lounge = &snapshot.voice["11"];
        assert_eq!(lounge.len(), 1);
        assert_eq!(lounge[0].name, "Annie");
        assert!(lounge[0].avatar.ends_with("/avatars/2/abc.webp?size=128"));
        assert!(lounge[0].muted);

        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "2", "channel_id": null}),
        );
        assert!(tracker.snapshot().voice.is_empty());

        tracker.apply(
            &Event::ChannelCreate,
            &json!({"guild_id": "10", "id": "12", "name": "Games", "type": 2, "position": 1}),
        );
        let names: Vec<_> = tracker.servers[0]
            .voice_channels
            .iter()
            .map(|channel| channel.name.as_str())
            .collect();
        assert_eq!(names, ["Lounge", "Games"]);

        tracker.apply(
            &Event::GuildUpdate,
            &json!({"id": "10", "name": "Renamed", "icon": "ghi"}),
        );
        let server = &tracker.servers[0];
        assert_eq!(server.name, "Renamed");
        assert!(
            server
                .icon
                .as_ref()
                .is_some_and(|icon| icon.contains("/icons/10/ghi.webp"))
        );
        assert_eq!(server.voice_channels.len(), 2, "the channels stay");
    }

    #[test]
    fn keeps_the_activities_going_on_in_voice_channels() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let instance = |users: &[&str]| {
            json!({
                "application_id": "880218394199220334",
                "composite_instance_id": "i-1-gc-11",
                "instance_id": "1",
                "launch_id": "2",
                "location": {"id": "gc-10-11", "kind": "gc", "channel_id": "11", "guild_id": "10"},
                "participants": users.iter().map(|user| json!({"user_id": user, "session_id": "s"})).collect::<Vec<_>>(),
            })
        };
        // READY_SUPPLEMENTAL lists those going on.
        assert!(tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [],
                "activity_instances": [instance(&["2"])]}]}),
        ));
        let activities = |tracker: &mut Tracker| {
            tracker.snapshot().voice_activities.get("11").map(|list| {
                list.iter()
                    .map(|found| found.users.len())
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(activities(&mut tracker), Some(vec![1]));
        assert_eq!(
            &*tracker.snapshot().voice_activities["11"][0].application,
            "880218394199220334"
        );
        // An update changes who is in it; the same again changes nothing.
        assert!(tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&["2", "3"])));
        assert!(!tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&["2", "3"])));
        assert_eq!(activities(&mut tracker), Some(vec![2]));
        // Nobody left in it, it has ended.
        assert!(tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&[])));
        assert_eq!(activities(&mut tracker), None);
        // Its channel deleted, no last update comes: it goes with it.
        assert!(tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&["2"])));
        assert_eq!(activities(&mut tracker), Some(vec![1]));
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "11", "guild_id": "10", "type": 2}),
        );
        assert_eq!(activities(&mut tracker), None);
    }

    /// A stage's channel deleted while it's live takes the stage along.
    #[test]
    fn a_stage_goes_with_its_channel() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Hall", "type": 13, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let stage = json!({"id": "90", "guild_id": "10", "channel_id": "11", "topic": "News"});
        assert!(tracker.apply(&Event::StageInstanceCreate, &stage));
        assert_eq!(tracker.servers[0].stages.len(), 1);
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "11", "guild_id": "10", "type": 13}),
        );
        assert!(tracker.servers[0].stages.is_empty());
    }

    #[test]
    fn keeps_voice_channels_statuses() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
                {"id": "12", "name": "Games", "type": 2, "position": 1},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        // CHANNEL_INFO gives a status to a busy voice channel, emoji included.
        assert!(tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "11", "status": "Spike84 il 👑 DI DISCORD 🔫"},
                {"id": "12"},
            ]}),
        ));
        let snapshot = tracker.snapshot();
        assert_eq!(
            snapshot.voice_status.get("11").map(|status| &**status),
            Some("Spike84 il 👑 DI DISCORD 🔫")
        );
        assert_eq!(snapshot.voice_status.get("12"), None);
        // An update changes it, and a null or blank one clears it.
        assert!(tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "12", "guild_id": "10", "status": " Purple Rain 💜 "}),
        ));
        assert_eq!(
            tracker
                .snapshot()
                .voice_status
                .get("12")
                .map(|status| &**status),
            Some("Purple Rain 💜")
        );
        assert!(tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "12", "guild_id": "10", "status": null}),
        ));
        assert_eq!(tracker.snapshot().voice_status.get("12"), None);
        // Nothing changed, nothing to redraw.
        assert!(!tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "11", "guild_id": "10", "status": "Spike84 il 👑 DI DISCORD 🔫"}),
        ));
    }

    #[test]
    fn keeps_when_voice_channels_sessions_started() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
                {"id": "12", "name": "Games", "type": 2, "position": 1},
                {"id": "13", "name": "general", "type": 0, "position": 2},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        // CHANNEL_INFO lists every channel, with a start time on busy voice
        // channels, written as seconds or as an ISO 8601 time.
        assert!(tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "11", "voice_start_time": 1_767_225_600},
                {"id": "12", "voice_start_time": "2026-01-01T00:10:00+00:00"},
                {"id": "13"},
            ]}),
        ));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.voice_started.get("11"), Some(&1_767_225_600));
        assert_eq!(snapshot.voice_started.get("12"), Some(&1_767_226_200));
        assert_eq!(snapshot.voice_started.get("13"), None);

        let shared = tracker.snapshot().voice_started;
        assert!(
            Arc::ptr_eq(&shared, &snapshot.voice_started),
            "unchanged, snapshots share the times"
        );
        assert!(
            !tracker.apply(
                &Event::VoiceChannelStartTimeUpdate,
                &json!({"id": "11", "guild_id": "10", "voice_start_time": 1_767_225_600}),
            ),
            "the same time again changes nothing"
        );

        // The last person leaving ends the session; the first joining
        // starts another.
        assert!(tracker.apply(
            &Event::VoiceChannelStartTimeUpdate,
            &json!({"id": "11", "guild_id": "10", "voice_start_time": null}),
        ));
        assert_eq!(tracker.snapshot().voice_started.get("11"), None);
        tracker.apply(
            &Event::VoiceChannelStartTimeUpdate,
            &json!({"id": "11", "guild_id": "10", "voice_start_time": 1_767_230_000}),
        );
        assert_eq!(
            tracker.snapshot().voice_started.get("11"),
            Some(&1_767_230_000)
        );

        // CHANNEL_INFO is whole: a voice channel it gives no time is quiet.
        assert!(tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "12", "voice_start_time": 1_767_226_200},
            ]}),
        ));
        let started = tracker.snapshot().voice_started;
        assert_eq!(started.get("11"), None);
        assert_eq!(started.get("12"), Some(&1_767_226_200));

        // An outage takes the times along with the voice states; the
        // server is asked again once it's back.
        tracker.apply(
            &Event::GuildDelete,
            &json!({"id": "10", "unavailable": true}),
        );
        assert!(tracker.snapshot().voice_started.is_empty());
        tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "12", "voice_start_time": 1_767_226_200},
            ]}),
        );

        // A deleted channel, or a server left, takes its times along.
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"guild_id": "10", "id": "12", "type": 2}),
        );
        assert_eq!(tracker.snapshot().voice_started.get("12"), None);
        tracker.apply(
            &Event::VoiceChannelStartTimeUpdate,
            &json!({"id": "11", "guild_id": "10", "voice_start_time": 1_767_230_000}),
        );
        tracker.apply(&Event::GuildDelete, &json!({"id": "10"}));
        assert!(tracker.snapshot().voice_started.is_empty());
    }

    #[test]
    fn tells_a_server_mute_from_ones_own() {
        let ready = json!({"user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let flags = |tracker: &mut Tracker| {
            let member = tracker.snapshot().voice["11"][0].clone();
            (
                member.muted,
                member.server_muted,
                member.deafened,
                member.server_deafened,
            )
        };
        let state = |extra: Value| {
            let mut state = json!({"guild_id": "10", "user_id": "2", "channel_id": "11"});
            state
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            state
        };
        tracker.apply(&Event::VoiceStateUpdate, &state(json!({"self_mute": true})));
        assert_eq!(flags(&mut tracker), (true, false, false, false));
        tracker.apply(
            &Event::VoiceStateUpdate,
            &state(json!({"mute": true, "deaf": true})),
        );
        assert_eq!(
            flags(&mut tracker),
            (true, true, true, true),
            "the server's"
        );
    }

    #[test]
    fn someone_joining_voice_in_one_server_leaves_the_last() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [
                {"user_id": "2", "channel_id": "11", "session_id": "theirs"},
            ]}]}),
        );
        // Server 20 says they joined; server 10 never said they left.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "20", "user_id": "2", "channel_id": "21", "session_id": "theirs"}),
        );
        let snapshot = tracker.snapshot();
        assert!(
            !snapshot.voice.contains_key("11"),
            "gone from the last server"
        );
        assert_eq!(snapshot.voice["21"].len(), 1);
    }

    #[test]
    fn a_bot_stays_in_voice_in_every_server() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let bot = |guild: &str, channel: &str| {
            json!({"guild_id": guild, "user_id": "7", "channel_id": channel,
                   "session_id": "bot", "member": {"user": {"id": "7", "username": "dj", "bot": true}}})
        };
        tracker.apply(&Event::VoiceStateUpdate, &bot("10", "11"));
        tracker.apply(&Event::VoiceStateUpdate, &bot("20", "21"));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.voice["11"].len(), 1, "still in the first server");
        assert_eq!(snapshot.voice["21"].len(), 1);
    }

    #[test]
    fn a_server_back_shows_its_calls_as_they_are_now() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [
                {"user_id": "2", "channel_id": "11", "session_id": "theirs"},
            ]}]}),
        );
        // Back from an outage, with someone else in the call now.
        tracker.apply(
            &Event::GuildCreate,
            &json!({"id": "10", "name": "Friends", "properties": {"name": "Friends"},
                    "channels": [], "roles": [], "voice_states": [
                {"user_id": "3", "channel_id": "11", "session_id": "new"},
            ]}),
        );
        let snapshot = tracker.snapshot();
        let ids: Vec<&str> = snapshot.voice["11"]
            .iter()
            .map(|member| member.user_id.as_str())
            .collect();
        assert_eq!(ids, ["3"]);
    }

    /// READY has no voice states: until READY_SUPPLEMENTAL brings them, an
    /// empty list doesn't say everyone left.
    #[test]
    fn who_is_in_voice_is_unknown_until_ready_supplemental() {
        let ready = |bot: bool| json!({"user": {"id": "1", "username": "me", "bot": bot}});
        let mut tracker = Tracker::from_ready("1".into(), &ready(false), Default::default());
        assert!(tracker.snapshot().voice_unknown);
        tracker.apply(&Event::ReadySupplemental, &json!({"guilds": []}));
        assert!(!tracker.snapshot().voice_unknown);
        // A bot gets none to wait for.
        let mut tracker = Tracker::from_ready("1".into(), &ready(true), Default::default());
        assert!(!tracker.snapshot().voice_unknown);
    }

    #[test]
    fn marks_this_account_in_voice_on_another_client() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [
                {"user_id": "1", "channel_id": "11", "session_id": "phone"},
                {"user_id": "2", "channel_id": "11", "session_id": "theirs"},
            ]}]}),
        );
        let elsewhere = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let mut members: Vec<_> = snapshot.voice["11"]
                .iter()
                .map(|member| (member.user_id.clone(), member.elsewhere))
                .collect();
            members.sort();
            members
        };
        assert_eq!(
            elsewhere(&mut tracker),
            [("1".into(), true), ("2".into(), false)],
            "only this account's state is another client's"
        );
        assert!(
            !tracker.in_voice_here("10"),
            "leaving would end the phone's call"
        );
        let update = json!({"guild_id": "10", "token": "t", "endpoint": "e"});
        assert!(tracker.moved(&Event::VoiceServerUpdate, &update).is_none());

        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "11", "session_id": "here"}),
        );
        assert_eq!(elsewhere(&mut tracker)[0], ("1".into(), false));
        assert!(tracker.in_voice_here("10"));
    }

    #[test]
    fn names_those_in_this_accounts_call_not_known_and_learns_bots_from_voice_states() {
        let ready = json!({"user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        for (user, channel) in [("2", "11"), ("3", "12")] {
            tracker.apply(
                &Event::VoiceStateUpdate,
                &json!({"guild_id": "10", "user_id": user, "channel_id": channel}),
            );
        }
        assert_eq!(tracker.unknown_in_call(), None, "not in a call");
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "11"}),
        );
        assert_eq!(
            tracker.unknown_in_call(),
            Some(("10".into(), vec!["2".into()])),
            "only those in its channel"
        );
        // A bot's voice state carries its member, which says so.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "4040404040", "channel_id": "11",
                "member": {"user": {"id": "4040404040", "username": "radio", "bot": true},
                    "roles": []}}),
        );
        assert!(crate::message::known_bot(4_040_404_040));
        assert!(!crate::message::known_bot(2));
        assert_eq!(
            tracker.unknown_in_call(),
            Some(("10".into(), vec!["2".into()]))
        );
    }

    #[test]
    fn follows_calls_and_streams_to_new_servers() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let update =
            json!({"guild_id": "10", "token": "new", "endpoint": "moved.discord.media:443"});
        assert!(
            tracker.moved(&Event::VoiceServerUpdate, &update).is_none(),
            "not in a call there"
        );
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "11", "session_id": "s"}),
        );
        let Some(Live::VoiceMoved { guild, server }) =
            tracker.moved(&Event::VoiceServerUpdate, &update)
        else {
            panic!("the call moved");
        };
        assert_eq!(guild, "10");
        assert_eq!(
            (
                server.session_id.as_str(),
                server.token.as_str(),
                server.endpoint.as_str()
            ),
            ("s", "new", "moved.discord.media:443")
        );
        let allocating = json!({"guild_id": "10", "token": "new", "endpoint": null});
        assert!(
            tracker
                .moved(&Event::VoiceServerUpdate, &allocating)
                .is_none()
        );

        // A stream moves where its last STREAM_CREATE said.
        let key = stream::key("10", "11", "1");
        let server_update =
            json!({"stream_key": key, "token": "t2", "endpoint": "moved.discord.media:443"});
        assert!(
            tracker
                .moved(&Event::StreamServerUpdate, &server_update)
                .is_none(),
            "a stream it isn't in"
        );
        tracker.apply(
            &Event::StreamCreate,
            &json!({"stream_key": key, "rtc_server_id": "rtc"}),
        );
        tracker.apply(
            &Event::StreamCreate,
            &json!({"stream_key": key, "rtc_server_id": "rtc2"}),
        );
        let Some(Live::StreamMoved(server)) =
            tracker.moved(&Event::StreamServerUpdate, &server_update)
        else {
            panic!("the stream moved");
        };
        assert_eq!(
            (
                server.rtc_server_id.as_str(),
                server.session_id.as_str(),
                server.token.as_str()
            ),
            ("rtc2", "s", "t2")
        );
        tracker.apply(
            &Event::StreamDelete,
            &json!({"stream_key": key, "reason": "user_requested"}),
        );
        assert!(
            tracker
                .moved(&Event::StreamServerUpdate, &server_update)
                .is_none()
        );
    }

    #[test]
    fn marks_voice_channels_this_account_can_join() {
        let hidden = r#"[{"id": "10", "type": 0, "allow": "0", "deny": "1024"},
                         {"id": "20", "type": 0, "allow": "1024", "deny": "0"}]"#;
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "1049600"}, {"id": "20", "permissions": "0"}],
                "channels": [
                    {"id": "11", "name": "Lounge", "type": 2, "position": 0},
                    {"id": "12", "name": "Staff", "type": 2, "position": 1,
                     "permission_overwrites": serde_json::from_str::<Value>(hidden).unwrap()},
                ]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let channels = |tracker: &mut Tracker| -> Vec<String> {
            tracker.snapshot().servers[0]
                .voice_channels()
                .filter(|channel| channel.marks.access == ready::Access::Join)
                .map(|channel| channel.name.clone())
                .collect()
        };
        assert_eq!(channels(&mut tracker), ["Lounge"]);
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": ["20"]}),
        );
        assert_eq!(channels(&mut tracker), ["Lounge", "Staff"]);
    }

    #[test]
    fn snapshots_share_who_is_in_voice_until_it_or_a_name_changes() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann"}],
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let join = |tracker: &mut Tracker, user: &str, muted: bool| {
            tracker.apply(
                &Event::VoiceStateUpdate,
                &json!({"guild_id": "10", "user_id": user, "channel_id": "11",
                        "self_mute": muted}),
            );
        };
        join(&mut tracker, "2", false);
        let first = tracker.snapshot();
        let same = tracker.snapshot();
        assert!(first.voice.same(&same.voice), "nothing changed");

        // A change to someone's voice state shows in the next snapshot.
        join(&mut tracker, "2", true);
        let muted = tracker.snapshot();
        assert!(!first.voice.same(&muted.voice));
        assert!(muted.voice["11"][0].muted);
        assert!(!first.voice["11"][0].muted, "published ones don't change");

        // So does a new server nickname.
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "2", "username": "ann",
                    "global_name": "Ann"}, "nick": "Annie", "roles": []}),
        );
        let renamed = tracker.snapshot();
        assert_eq!(renamed.voice["11"][0].name, "Annie");
        assert!(tracker.snapshot().voice.same(&renamed.voice));

        // Someone unknown is learned elsewhere, which changes no version:
        // their name shows all the same.
        join(&mut tracker, "3", false);
        let unknown = tracker.snapshot();
        let name = |snapshot: &Snapshot, user: &str| {
            let members = &snapshot.voice["11"];
            let member = members.iter().find(|member| member.user_id == user);
            member.unwrap().name.clone()
        };
        assert_eq!(name(&unknown, "3"), "Discord user");
        tracker
            .write_names()
            .learn_user(&json!({"id": "3", "username": "cid", "global_name": "Cid"}));
        let learned = tracker.snapshot();
        assert_eq!(name(&learned, "3"), "Cid");
        assert!(!unknown.voice.same(&learned.voice));
        assert!(tracker.snapshot().voice.same(&learned.voice));

        // Leaving empties the channel.
        for user in ["2", "3"] {
            tracker.apply(
                &Event::VoiceStateUpdate,
                &json!({"guild_id": "10", "user_id": user, "channel_id": null}),
            );
        }
        assert!(tracker.snapshot().voice.is_empty());
    }

    /// A change to a server nobody is in voice in made everyone in voice
    /// again, in a new map the core then looked through every server for.
    #[test]
    fn who_is_in_voice_stays_shared_while_other_servers_change() {
        let lounge = |id: &str, channel: &str| {
            json!({"id": id, "properties": {"name": id}, "channels": [
                {"id": channel, "name": "Lounge", "type": 2, "position": 0},
            ]})
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann"}],
            "guilds": [lounge("10", "11"), lounge("20", "21")],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let state = json!({"guild_id": "10", "user_id": "2", "channel_id": "11"});
        tracker.apply(&Event::VoiceStateUpdate, &state);
        let first = tracker.snapshot();
        let rename = |tracker: &mut Tracker, id: &str| {
            tracker.apply(&Event::GuildUpdate, &json!({"id": id, "name": "Renamed"}));
        };
        rename(&mut tracker, "20");
        let kept = tracker.voice_kept.as_ref().unwrap();
        assert_eq!(kept.servers.len(), 1, "the other isn't held as it was");
        assert!(still_there(&kept.servers, &tracker.servers));
        assert!(tracker.snapshot().voice.same(&first.voice));
        // The same voice state again changes nothing either.
        tracker.apply(&Event::VoiceStateUpdate, &state);
        assert!(tracker.snapshot().voice.same(&first.voice));
        // A role's colour there would show: that server is looked at again.
        rename(&mut tracker, "10");
        let kept = tracker.voice_kept.as_ref().unwrap();
        assert!(!still_there(&kept.servers, &tracker.servers));
        tracker.snapshot();
        let kept = tracker.voice_kept.as_ref().unwrap();
        assert!(still_there(&kept.servers, &tracker.servers));
    }

    #[test]
    fn people_in_voice_wear_their_decorations() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let worn = |tracker: &mut Tracker, user: &str| {
            let snapshot = tracker.snapshot();
            let member = snapshot.voice["11"]
                .iter()
                .find(|member| member.user_id == user)
                .expect("in voice");
            member.decoration.clone()
        };
        let is = |worn: Option<Arc<str>>, sku: &str| {
            worn.is_some_and(|url| url.ends_with(&format!("/{sku}/static")))
        };
        // Someone joining with their member object.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "2", "channel_id": "11",
                    "member": {"roles": [], "user": {"id": "2", "username": "ann",
                        "avatar_decoration_data": {"asset": "a", "sku_id": "77"}}}}),
        );
        assert!(is(worn(&mut tracker, "2"), "77"), "their own");
        // The server's own goes first, put on during the call, and off.
        let update = |tracker: &mut Tracker, data: Value| {
            tracker.apply(
                &Event::GuildMemberUpdate,
                &json!({"guild_id": "10", "user": {"id": "2", "username": "ann"},
                        "roles": [], "avatar_decoration_data": data}),
            );
        };
        update(&mut tracker, json!({"asset": "b", "sku_id": "78"}));
        assert!(is(worn(&mut tracker, "2"), "78"), "the server's own first");
        update(&mut tracker, Value::Null);
        assert!(is(worn(&mut tracker, "2"), "77"));
        // One who joined unknown, learned later: no version changes then.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "3", "channel_id": "11"}),
        );
        assert_eq!(worn(&mut tracker, "3"), None);
        tracker.write_names().learn_user(&json!({"id": "3",
            "avatar_decoration_data": {"asset": "c", "sku_id": "79"}}));
        assert!(is(worn(&mut tracker, "3"), "79"));
        // A bot wears none.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "4", "channel_id": "11",
                    "member": {"roles": [], "user": {"id": "4", "username": "dj",
                        "bot": true, "avatar_decoration_data": null}}}),
        );
        assert_eq!(worn(&mut tracker, "4"), None);
    }
}
