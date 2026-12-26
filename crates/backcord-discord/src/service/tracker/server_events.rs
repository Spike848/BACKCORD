//! What each gateway event changes in the servers, their channels and members.

use super::*;

/// When a voice channel's session started, in Unix seconds, as Discord
/// writes it: VOICE_CHANNEL_START_TIME_UPDATE gives seconds, and CHANNEL_INFO
/// is documented as an ISO 8601 time, so either is read; `null` is none.
fn start_time(value: &Value) -> Option<u64> {
    match value {
        Value::Number(seconds) => seconds.as_u64(),
        Value::String(text) => text
            .parse()
            .ok()
            .or_else(|| crate::message::iso_ms(text).map(|ms| ms / 1000)),
        _ => None,
    }
    .filter(|seconds| *seconds > 0)
}

impl Tracker {
    pub(super) fn apply_servers(&mut self, event: &Event, data: &Value) -> bool {
        if matches!(
            event,
            Event::GuildEmojisUpdate | Event::GuildCreate | Event::GuildUpdate | Event::GuildDelete
        ) {
            self.status_emoji = std::sync::Mutex::new(None);
        }
        match event {
            Event::SessionsReplace => self.sessions(data),
            Event::ReadySupplemental => {
                self.voice_unknown = false;
                // The DMs left out of READY to make it smaller.
                for channel in data["lazy_private_channels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    self.unreads.learn_channel(channel);
                    self.marks_hold_until = 0;
                    self.put_private(channel);
                }
                crate::sightings::forget();
                for presence in data["merged_presences"]["friends"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    crate::sightings::saw(presence["user_id"].as_str(), presence);
                    self.presence(presence["user_id"].as_str(), presence);
                }
                // Servers' presences, for the people of DMs who aren't
                // friends but share a server, as Discord's DM list shows them.
                for presence in data["merged_presences"]["guilds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_array)
                    .flatten()
                {
                    let user = presence["user_id"].as_str();
                    crate::sightings::saw(user, presence);
                    if user.is_some_and(|user| self.in_private(user)) {
                        self.presence(user, presence);
                    } else if let Some(user) = user {
                        // Platform Indicators show them wherever they're drawn.
                        crate::platforms::learn(user, presence);
                    }
                }
                for guild in data["guilds"].as_array().into_iter().flatten() {
                    let Some(id) = guild["id"].as_str() else {
                        continue;
                    };
                    for state in guild["voice_states"].as_array().into_iter().flatten() {
                        self.voice_state(id, state);
                    }
                    for instance in guild["activity_instances"].as_array().into_iter().flatten() {
                        self.activity_instance(instance);
                    }
                }
                self.learn_members(&data["guilds"], &data["merged_members"]);
                true
            }
            Event::StageInstanceCreate
            | Event::StageInstanceUpdate
            | Event::StageInstanceDelete => {
                let (Some(server), Some(stage)) = (
                    data["guild_id"]
                        .as_str()
                        .and_then(|guild| self.server_mut(guild)),
                    ready::StageInstance::parse(data),
                ) else {
                    return false;
                };
                server.put_stage(stage, *event == Event::StageInstanceDelete)
            }
            Event::VoiceStateUpdate => {
                match data["guild_id"].as_str() {
                    Some(guild) => self.voice_state(guild, data),
                    // In a DM or group DM call.
                    None => self.voice_state(PRIVATE, data),
                }
                true
            }
            // Calls in DMs and group DMs. Discord sends one for each call
            // going on when BACKCORD connects, as its capabilities ask.
            Event::CallCreate | Event::CallUpdate => {
                let Some(channel) = data["channel_id"].as_str() else {
                    return false;
                };
                let ringing = data["ringing"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|user| user.as_str().map(str::to_owned))
                    .collect();
                self.calls.insert(channel.to_owned(), ringing);
                for state in data["voice_states"].as_array().into_iter().flatten() {
                    self.voice_state(PRIVATE, state);
                }
                true
            }
            Event::CallDelete => {
                let Some(channel) = data["channel_id"].as_str() else {
                    return false;
                };
                self.calls.remove(channel);
                self.voice_mut()
                    .retain(|(guild, _), entry| guild != PRIVATE || entry.channel != channel);
                true
            }
            // What a partial READY couldn't say was deleted, as the answer
            // to op 30 lists what's left.
            Event::DeletedEntityIds => data["guild_id"]
                .as_str()
                .and_then(|guild| self.server_mut(guild))
                .is_some_and(|server| server.keep_entities(data)),
            Event::GuildCreate => {
                let known = data["id"]
                    .as_str()
                    .and_then(|id| self.servers.iter().find(|known| known.id == id));
                let server = match known {
                    // Only what changed since the version BACKCORD has.
                    Some(known) if ready::is_partial(data) => Some(known.merge_partial(data)),
                    _ => ready::server(data),
                };
                let Some(server) = server else {
                    return false;
                };
                // Still out: what was known of it stays.
                if server.unavailable
                    && let Some(known) = self.server_mut(&server.id)
                {
                    known.unavailable = true;
                    return true;
                }
                // Its calls as they are now: those it had before it went
                // out may have left meanwhile.
                self.voice_mut().retain(|(guild, _), _| *guild != server.id);
                for state in data["voice_states"].as_array().into_iter().flatten() {
                    self.voice_state(&server.id, state);
                }
                for instance in data["activity_instances"].as_array().into_iter().flatten() {
                    self.activity_instance(instance);
                }
                for member in data["members"].as_array().into_iter().flatten() {
                    self.learn_member(&server.id, member);
                }
                // The presences it comes with, for whoever hears them all.
                for presence in data["presences"].as_array().into_iter().flatten() {
                    crate::sightings::saw(presence["user"]["id"].as_str(), presence);
                }
                let mut server = server;
                if let Some(known) = self.servers.iter().find(|known| known.id == server.id) {
                    server.keep_names(known);
                }
                self.servers.retain(|known| known.id != server.id);
                self.servers.push(Arc::new(server));
                self.sort_servers();
                true
            }
            Event::RelationshipAdd | Event::RelationshipUpdate => {
                self.relationship(data);
                true
            }
            Event::RelationshipRemove => {
                let id = data["id"].as_str().or_else(|| data["user_id"].as_str());
                let known = self.friends.len();
                self.friends.retain(|friend| Some(friend.as_str()) != id);
                let unfriended = self.friends.len() != known;
                self.people_sets = std::sync::OnceLock::new();
                self.people_generation += 1;
                self.blocked.retain(|blocked| Some(blocked.as_str()) != id);
                self.ignored.retain(|ignored| Some(ignored.as_str()) != id);
                if let Some(id) = id {
                    self.requests.remove(id);
                    self.nicknames.remove(id);
                    self.friends_since.remove(id);
                    if unfriended {
                        self.forget_unheard_presence(id);
                    }
                }
                true
            }
            Event::GuildMemberUpdate => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                self.learn_member(guild, data);
                true
            }
            // Someone joined: known by name at once, and counted, as
            // Discord's client counts the server's members. This account's
            // own joining comes counted with its GUILD_CREATE.
            Event::GuildMemberAdd => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                self.learn_member(guild, data);
                if data["user"]["id"].as_str() != Some(self.me.as_str()) {
                    self.recount(guild, 1);
                }
                true
            }
            // Someone left, was kicked or was banned: forgotten as a member,
            // out of the server's count and out of its voice channels at
            // once. A server this account left goes with its GUILD_DELETE.
            Event::GuildMemberRemove => {
                let (Some(guild), Some(user)) =
                    (data["guild_id"].as_str(), data["user"]["id"].as_str())
                else {
                    return false;
                };
                self.write_names().forget_member(guild, user);
                crate::chat_marks::saw_leave(guild, user);
                if user == self.me {
                    return false;
                }
                self.voice_mut()
                    .remove(&(guild.to_owned(), user.to_owned()));
                self.recount(guild, -1);
                true
            }
            Event::GuildRoleCreate | Event::GuildRoleUpdate | Event::GuildRoleDelete => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                if *event == Event::GuildRoleDelete {
                    if let Some(role) = data["role_id"].as_str() {
                        server.remove_role(role);
                    }
                } else {
                    server.put_role(&data["role"]);
                }
                true
            }
            // The settings of type 1 hold the status.
            Event::UserSettingsProtoUpdate if data["settings"]["type"] == 1 => {
                let Some(encoded) = data["settings"]["proto"].as_str() else {
                    return false;
                };
                self.settings(encoded);
                true
            }
            Event::GuildScheduledEventCreate
            | Event::GuildScheduledEventUpdate
            | Event::GuildScheduledEventDelete => {
                let (Some(server), Some(mut scheduled)) = (
                    data["guild_id"]
                        .as_str()
                        .and_then(|guild| self.server_mut(guild)),
                    ready::ScheduledEvent::parse(data),
                ) else {
                    return false;
                };
                // A dispatch without the exceptions keeps those known.
                if data.get("guild_scheduled_event_exceptions").is_none()
                    && let Some(known) = server.events.iter().find(|known| known.id == scheduled.id)
                {
                    scheduled.exceptions.clone_from(&known.exceptions);
                }
                let counted = data.get("user_count").is_some();
                server.put_event(
                    scheduled,
                    *event == Event::GuildScheduledEventDelete,
                    counted,
                );
                true
            }
            Event::GuildScheduledEventExceptionCreate
            | Event::GuildScheduledEventExceptionUpdate
            | Event::GuildScheduledEventExceptionDelete => {
                let (Some(guild), Some((id, exception))) = (
                    data["guild_id"].as_str(),
                    crate::scheduled_event::Exception::parse(data),
                ) else {
                    return false;
                };
                let deleted = *event == Event::GuildScheduledEventExceptionDelete;
                self.server_mut(guild)
                    .is_some_and(|server| server.put_exception(&id, exception, deleted))
            }
            // Interest in a whole event; one occurrence's of a recurring
            // event, with its exception id, isn't counted, but this
            // account's own answer for it is kept.
            Event::GuildScheduledEventUserAdd | Event::GuildScheduledEventUserRemove => {
                let me = data["user_id"].as_str() == Some(self.me.as_str());
                let (Some(guild), Some(id)) = (
                    data["guild_id"].as_str(),
                    data["guild_scheduled_event_id"].as_str(),
                ) else {
                    return false;
                };
                let added = *event == Event::GuildScheduledEventUserAdd;
                if let Some(exception) = data["guild_scheduled_event_exception_id"].as_str() {
                    let answer = added.then(|| {
                        data["response"].as_u64() != Some(crate::scheduled_event::UNINTERESTED)
                    });
                    return me
                        && self
                            .server_mut(guild)
                            .is_some_and(|server| server.event_occurrence(id, exception, answer));
                }
                self.server_mut(guild)
                    .is_some_and(|server| server.event_user(id, added, me))
            }
            Event::GuildEmojisUpdate => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                server.emojis = std::sync::Arc::new(ready::emojis(&data["emojis"]));
                true
            }
            // The sticker picker lists the server's own stickers from here.
            Event::GuildStickersUpdate => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                server.stickers =
                    std::sync::Arc::new(crate::stickers::parse_all(&data["stickers"]));
                true
            }
            // Carries the server's own fields, without its channels or members.
            Event::GuildUpdate => {
                let (Some(update), Some(known)) = (
                    ready::server(data),
                    data["id"].as_str().and_then(|id| self.server_mut(id)),
                ) else {
                    return false;
                };
                known.take_properties(update, data);
                self.sort_servers();
                true
            }
            // This account's Nitro, name and avatar can change while
            // connected, the last two from its profile editor.
            Event::UserUpdate if data["id"].as_str() == Some(self.me.as_str()) => {
                let premium = premium_type(data);
                let shown = |tracker: &Self| {
                    let names = tracker.read_names();
                    (
                        names.user_name(&tracker.me).map(str::to_owned),
                        names.avatar(None, &tracker.me),
                        names.decoration(None, &tracker.me),
                        names.nameplate(None, &tracker.me),
                        names.style(None, &tracker.me),
                        names.server_tag(&tracker.me).cloned(),
                    )
                };
                let before = shown(self);
                self.learn_user(data);
                let mfa = data["mfa_enabled"].as_bool().unwrap_or(self.mfa);
                // Only this account's own USER_UPDATE has `email`, null
                // for none.
                let email = data.get("email").map_or(self.email, Value::is_string);
                let verified = data["verified"].as_bool().unwrap_or(self.email_verified);
                let nsfw = data["nsfw_allowed"].as_bool().unwrap_or(self.nsfw_allowed);
                // The custom typing indicator, when the update carries it.
                let typing_style = match data.get("typing_indicator_style") {
                    Some(style) => crate::typing_style::TypingStyle::parse(style),
                    None => self.typing_style.clone(),
                };
                let changed = typing_style != self.typing_style
                    || premium != self.premium
                    || mfa != self.mfa
                    || email != self.email
                    || verified != self.email_verified
                    || nsfw != self.nsfw_allowed
                    || shown(self) != before;
                self.premium = premium;
                self.mfa = mfa;
                self.email = email;
                self.email_verified = verified;
                self.nsfw_allowed = nsfw;
                self.typing_style = typing_style;
                changed
            }
            // What Discord asks of the account before it may go on, or
            // null once done.
            Event::UserRequiredActionUpdate => {
                let action = required_action(&data["required_action"]);
                let changed = action != self.required_action;
                self.required_action = action;
                changed
            }
            // An outage, with `unavailable`, keeps the server as last known
            // until its GUILD_CREATE; without, this account left it.
            Event::GuildDelete => {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                // Its calls' start times go with its voice states, whether
                // it left or is out: back, it's asked again.
                if let Some(server) = self.servers.iter().find(|server| server.id == id)
                    && server
                        .voice_channels
                        .iter()
                        .any(|channel| self.voice_started.contains_key(&channel.id))
                {
                    let started = Arc::make_mut(&mut self.voice_started);
                    for channel in &server.voice_channels {
                        started.remove(&channel.id);
                    }
                }
                if let Some(server) = self.servers.iter().find(|server| server.id == id)
                    && server
                        .voice_channels
                        .iter()
                        .any(|channel| self.voice_status.contains_key(&channel.id))
                {
                    let statuses = Arc::make_mut(&mut self.voice_status);
                    for channel in &server.voice_channels {
                        statuses.remove(&channel.id);
                    }
                }
                // Its Activities too: GUILD_CREATE only adds those going on.
                if let Some(server) = self.servers.iter().find(|server| server.id == id)
                    && server
                        .voice_channels
                        .iter()
                        .any(|channel| self.voice_activities.contains_key(&channel.id))
                {
                    let activities = Arc::make_mut(&mut self.voice_activities);
                    for channel in &server.voice_channels {
                        activities.remove(&channel.id);
                    }
                }
                if data["unavailable"].as_bool() == Some(true) {
                    if let Some(server) = self.server_mut(id) {
                        server.unavailable = true;
                    }
                } else {
                    self.servers.retain(|server| server.id != id);
                }
                self.voice_mut().retain(|(guild, _), _| guild != id);
                true
            }
            Event::ChannelCreate | Event::ChannelUpdate | Event::ChannelDelete
                if data["guild_id"].is_null() =>
            {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                // An update that doesn't say who's in it leaves them as they
                // were.
                let people = (data["recipients"].is_null() && data["recipient_ids"].is_null())
                    .then(|| self.private.iter().find(|private| private.id == id))
                    .flatten()
                    .map(|private| private.recipients.clone());
                self.private.retain(|private| private.id != id);
                self.people_sets = std::sync::OnceLock::new();
                // A group left during its call hears no more of the call,
                // CALL_DELETE included.
                if *event == Event::ChannelDelete {
                    // A DM closed during this client's call goes on with it:
                    // its voice state is what has leaving tell Discord.
                    let calling = data["type"] != 3
                        && self.in_voice_here(PRIVATE)
                        && self.voice_channel(PRIVATE) == Some(id);
                    if !calling && self.calls.remove(id).is_some() {
                        self.voice_mut()
                            .retain(|(guild, _), entry| guild != PRIVATE || entry.channel != id);
                    }
                    self.previews.remove(id);
                    self.previews_asked.remove(id);
                } else {
                    self.put_private(data);
                    if let Some(people) = people
                        && let Some(private) =
                            self.private.iter_mut().find(|private| private.id == id)
                    {
                        private.recipients = people;
                    }
                }
                true
            }
            Event::ChannelRecipientAdd | Event::ChannelRecipientRemove => {
                let (Some(channel), Some(user)) =
                    (data["channel_id"].as_str(), data["user"]["id"].as_str())
                else {
                    return false;
                };
                self.learn_user(&data["user"]);
                let Some(private) = self
                    .private
                    .iter_mut()
                    .find(|private| private.id == channel)
                else {
                    return false;
                };
                private.recipients.retain(|known| known != user);
                if *event == Event::ChannelRecipientAdd {
                    private.recipients.push(user.to_owned());
                }
                self.people_sets = std::sync::OnceLock::new();
                true
            }
            // A DM moves to the top of the list with each new message.
            Event::MessageCreate if data["guild_id"].is_null() => {
                let channel = data["channel_id"].as_str().unwrap_or_default();
                if self.private.iter().any(|private| private.id == channel) {
                    return true;
                }
                crate::botlogin::lists_dms() && self.list_written_dm(data)
            }
            // Friends' presences, and a server's for the people of DMs; the
            // member list takes servers' presences too.
            Event::PresenceUpdate => {
                let user = data["user"]["id"].as_str();
                crate::sightings::saw(user, data);
                if !data["guild_id"].is_null() && !user.is_some_and(|user| self.in_private(user)) {
                    // Where they're online still shows beside their
                    // messages, profile and voice channel row.
                    if let Some(user) = user {
                        crate::platforms::learn(user, data);
                    }
                    return false;
                }
                self.presence(user, data) && self.shows_presence(user)
            }
            // A member list's rows carry presences, which the DMs of those
            // people show too. The list everyone reads counts every member
            // of the server, as Discord's client takes its count from it.
            Event::GuildMemberListUpdate => {
                let mut changed = false;
                if data["id"] == "everyone"
                    && let (Some(guild), Some(count)) =
                        (data["guild_id"].as_str(), data["member_count"].as_u64())
                    && self
                        .servers
                        .iter()
                        .any(|server| server.id == guild && server.member_count != Some(count))
                    && let Some(server) = self.server_mut(guild)
                {
                    server.member_count = Some(count);
                    changed = true;
                }
                for op in data["ops"].as_array().into_iter().flatten() {
                    let items = op["items"].as_array().map_or(&[][..], Vec::as_slice);
                    for member in items
                        .iter()
                        .chain([&op["item"]])
                        .map(|item| &item["member"])
                    {
                        let user = member["user"]["id"].as_str();
                        if member["presence"].is_object() {
                            crate::sightings::saw(user, &member["presence"]);
                        }
                        if member["presence"].is_object()
                            && user.is_some_and(|user| self.in_private(user))
                        {
                            changed |= self.presence(user, &member["presence"])
                                && self.shows_presence(user);
                        }
                    }
                }
                changed
            }
            Event::ChannelCreate | Event::ChannelUpdate | Event::ChannelDelete => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let Some(server) = self.server_mut(guild) else {
                    return false;
                };
                if *event == Event::ChannelDelete {
                    server.remove_channel(id);
                    server.stages.retain(|stage| stage.channel != id);
                    self.voice_start(id, None);
                    self.voice_status_set(id, None);
                    // An Activity there gets no last update either.
                    if self.voice_activities.contains_key(id) {
                        Arc::make_mut(&mut self.voice_activities).remove(id);
                    }
                    // Those still in it, whose leaving may come after, go
                    // with it rather than show in voice somewhere unlisted.
                    self.voice_mut().retain(|_, entry| entry.channel != id);
                } else {
                    server.put_channel(data);
                }
                true
            }
            Event::VoiceChannelStartTimeUpdate => {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                self.voice_start(id, start_time(&data["voice_start_time"]))
            }
            Event::VoiceChannelStatusUpdate => {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                self.voice_status_set(id, data["status"].as_str())
            }
            Event::EmbeddedActivityUpdateV2 => self.activity_instance(data),
            // The answer to op 43, which lists each of the server's voice
            // channels, with a start time only while one is busy.
            // The answer is whole: a voice channel of the server it gives no
            // time has no call going on.
            Event::ChannelInfo => {
                let given: HashMap<&str, u64> = data["channels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|channel| {
                        Some((
                            channel["id"].as_str()?,
                            start_time(&channel["voice_start_time"])?,
                        ))
                    })
                    .collect();
                let quiet: Vec<String> = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.servers.iter().find(|server| server.id == guild))
                    .into_iter()
                    .flat_map(|server| &server.voice_channels)
                    .filter(|channel| {
                        !given.contains_key(channel.id.as_str())
                            && self.voice_started.contains_key(&channel.id)
                    })
                    .map(|channel| channel.id.clone())
                    .collect();
                let mut changed = false;
                for channel in quiet {
                    changed |= self.voice_start(&channel, None);
                }
                for (channel, started) in given {
                    changed |= self.voice_start(channel, Some(started));
                }
                // Statuses: the answer is whole, so a voice channel of the
                // server it gives none has none.
                let statuses: HashMap<&str, &str> = data["channels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|channel| {
                        Some((channel["id"].as_str()?, channel["status"].as_str()?))
                    })
                    .collect();
                let voice_ids: Vec<String> = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.servers.iter().find(|server| server.id == guild))
                    .into_iter()
                    .flat_map(|server| &server.voice_channels)
                    .map(|channel| channel.id.clone())
                    .collect();
                tracing::info!(
                    guild = data["guild_id"].as_str().unwrap_or_default(),
                    statuses = statuses.len(),
                    "voice channels' statuses came"
                );
                for channel in voice_ids {
                    changed |=
                        self.voice_status_set(&channel, statuses.get(channel.as_str()).copied());
                }
                changed
            }
            Event::ThreadCreate | Event::ThreadUpdate | Event::ThreadDelete => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let Some(server) = self.server_mut(guild) else {
                    return false;
                };
                if *event == Event::ThreadDelete {
                    server.remove_channel(id);
                } else {
                    server.put_thread(data);
                }
                true
            }
            Event::ThreadListSync => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                // The active threads of the channels it lists, or of the
                // whole server when it lists none, are all here: another
                // that was active is gone. An archived one, which it never
                // gives, stays.
                let channels = data["channel_ids"].as_array();
                if channels.is_some() || data["threads"].is_array() {
                    let active: HashSet<&str> = data["threads"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|thread| thread["id"].as_str())
                        .collect();
                    server.threads.retain(|known| {
                        active.contains(known.id.as_str())
                            || known.thread.as_ref().is_some_and(|thread| thread.archived)
                            || channels.is_some_and(|channels| {
                                !channels
                                    .iter()
                                    .any(|channel| channel.as_str() == known.parent.as_deref())
                            })
                    });
                }
                for thread in data["threads"].as_array().into_iter().flatten() {
                    server.put_thread(thread);
                }
                for member in data["members"].as_array().into_iter().flatten() {
                    if let Some(thread) = member["id"].as_str().and_then(|id| server.thread_mut(id))
                    {
                        thread.join(member);
                    }
                }
                // Each thread's newest message, which its row in a list of
                // threads shows.
                let recent = data["most_recent_messages"].as_array();
                for message in recent.into_iter().flatten() {
                    if let Some(thread) = message["channel_id"]
                        .as_str()
                        .and_then(|id| server.thread_mut(id))
                    {
                        thread.sent(message);
                    }
                }
                let guild = data["guild_id"].as_str();
                let mut names = self
                    .names
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                for message in recent.into_iter().flatten() {
                    names.learn_message(guild, message);
                }
                true
            }
            Event::ThreadMemberUpdate => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(id))
                else {
                    return false;
                };
                thread.join(data);
                true
            }
            // Whether this account joined or left; others' only change
            // the thread's member count, which BACKCORD doesn't show.
            Event::ThreadMembersUpdate => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let me = self.me.clone();
                let added = data["added_members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|member| member["user_id"] == me.as_str());
                let removed = data["removed_member_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|user| *user == me.as_str());
                let count = data["member_count"]
                    .as_u64()
                    .and_then(|count| u32::try_from(count).ok());
                let preview = ready::member_preview(&data["member_ids_preview"]);
                let known = self
                    .servers
                    .iter()
                    .find(|server| server.id == guild)
                    .and_then(|server| server.threads.iter().find(|thread| thread.id == id))
                    .and_then(|thread| thread.thread.as_deref());
                // Someone else coming or going changes only the count a
                // list of threads shows.
                let recounted = known.is_some_and(|known| {
                    count.is_some_and(|count| count != known.members)
                        || preview
                            .as_ref()
                            .is_some_and(|preview| *preview != known.member_preview)
                });
                if added.is_none() && !removed && !recounted {
                    return false;
                }
                if let Some(member) = added {
                    self.unreads.joined_thread(id, member);
                    self.marks_hold_until = 0;
                }
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(id))
                else {
                    return false;
                };
                if let Some(count) = count {
                    thread.members = count;
                }
                if let Some(preview) = preview {
                    thread.member_preview = preview;
                }
                match added {
                    Some(member) => thread.join(member),
                    None if removed => thread.leave(),
                    None => {}
                }
                true
            }
            // Many of a thread's messages deleted at once count down too.
            Event::MessageDeleteBulk => {
                let (Some(guild), Some(channel)) =
                    (data["guild_id"].as_str(), data["channel_id"].as_str())
                else {
                    return false;
                };
                let known = self
                    .servers
                    .iter()
                    .find(|server| server.id == guild)
                    .is_some_and(|server| server.threads.iter().any(|thread| thread.id == channel));
                if !known {
                    return false;
                }
                let gone = data["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|id| id.as_str() != Some(channel))
                    .count() as u64;
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(channel))
                else {
                    return false;
                };
                thread.messages = thread.messages.saturating_sub(gone);
                true
            }
            // A thread counts its messages, which its first message in its
            // channel shows; Discord doesn't send the thread again for it.
            Event::MessageCreate | Event::MessageDelete => {
                let (Some(guild), Some(channel)) =
                    (data["guild_id"].as_str(), data["channel_id"].as_str())
                else {
                    return false;
                };
                let known = self
                    .servers
                    .iter()
                    .find(|server| server.id == guild)
                    .is_some_and(|server| server.threads.iter().any(|thread| thread.id == channel));
                if !known {
                    return false;
                }
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(channel))
                else {
                    return false;
                };
                // Its first message isn't counted: one pointing at the
                // message it was started from, or a forum post's own, which
                // has the post's id.
                let starter = data["type"] == 21;
                let counted = !starter && data["id"].as_str() != Some(channel);
                if *event == Event::MessageCreate {
                    thread.messages += u64::from(counted);
                    if !starter {
                        thread.sent(data);
                    }
                    // A message opens an archived thread again.
                    thread.archived = false;
                } else if counted {
                    thread.messages = thread.messages.saturating_sub(1);
                }
                true
            }
            // Large servers report voice in these until subscribed.
            Event::PassiveUpdateV1 | Event::PassiveUpdateV2 => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                let members = data["members"]
                    .as_array()
                    .or_else(|| data["updated_members"].as_array());
                for member in members.into_iter().flatten() {
                    self.learn_member(guild, member);
                }
                if *event == Event::PassiveUpdateV1 {
                    self.voice_mut().retain(|(server, _), _| server != guild);
                }
                let states = data["voice_states"]
                    .as_array()
                    .or_else(|| data["updated_voice_states"].as_array());
                for state in states.into_iter().flatten() {
                    self.voice_state(guild, state);
                }
                for user in data["removed_voice_states"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let Some(user) = user.as_str() {
                        self.voice_mut()
                            .remove(&(guild.to_owned(), user.to_owned()));
                    }
                }
                true
            }
            Event::GuildMembersChunk => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                for member in data["members"].as_array().into_iter().flatten() {
                    self.learn_member(guild, member);
                }
                // Dead Members: those asked for who aren't members.
                for user in data["not_found"].as_array().into_iter().flatten() {
                    if let Some(user) = user.as_str() {
                        crate::chat_marks::saw_leave(guild, user);
                    }
                }
                true
            }
            // Discord sends STREAM_CREATE to the streamer and those who
            // watch, naming the stream's server again when it moves.
            Event::StreamCreate | Event::StreamUpdate | Event::StreamDelete => {
                let Some(key) = data["stream_key"].as_str() else {
                    return false;
                };
                let rtc = data["rtc_server_id"].as_str().map(str::to_owned);
                match (event, rtc) {
                    (Event::StreamDelete, _) => {
                        self.streams.remove(key);
                    }
                    (Event::StreamCreate, Some(rtc)) => {
                        self.streams.insert(key.to_owned(), rtc);
                    }
                    (Event::StreamUpdate, Some(rtc)) => {
                        if let Some(known) = self.streams.get_mut(key) {
                            *known = rtc;
                        }
                    }
                    _ => {}
                }
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn follows_who_is_interested_in_a_servers_events() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [],
                "guild_scheduled_events": [{"id": "50", "guild_id": "10", "name": "Quiz",
                    "scheduled_start_time": "2030-01-01T10:00:00+00:00", "status": 1,
                    "entity_type": 3, "entity_metadata": {"location": "Park"}}]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let user = |user: &str| json!({"guild_id": "10", "guild_scheduled_event_id": "50", "user_id": user});
        assert!(tracker.apply(&Event::GuildScheduledEventUserAdd, &user("2")));
        assert!(tracker.apply(&Event::GuildScheduledEventUserAdd, &user("1")));
        let event = &tracker.servers[0].events[0];
        assert_eq!((event.interested, event.mine), (2, true));
        assert!(tracker.apply(&Event::GuildScheduledEventUserRemove, &user("2")));
        // One occurrence's interest isn't the event's.
        let mut occurrence = user("3");
        occurrence["guild_scheduled_event_exception_id"] = json!("51");
        assert!(!tracker.apply(&Event::GuildScheduledEventUserAdd, &occurrence));
        // This account's answer for the occurrence shown is kept apart.
        let shown = crate::scheduled_event::occurrence_id("2030-01-01T10:00:00+00:00").unwrap();
        let mut own = user("1");
        own["guild_scheduled_event_exception_id"] = json!(shown);
        own["response"] = json!(0);
        assert!(tracker.apply(&Event::GuildScheduledEventUserAdd, &own));
        let event = &tracker.servers[0].events[0];
        assert_eq!(
            (event.interested, event.mine, event.occurrence),
            (1, true, Some(false))
        );
        assert!(tracker.apply(&Event::GuildScheduledEventUserRemove, &own));
        assert_eq!(tracker.servers[0].events[0].occurrence, None);
        // The list Discord answers replaces what was known.
        let listed = ready::ScheduledEvent {
            interested: 9,
            ..tracker.servers[0].events[0].clone()
        };
        assert!(tracker.put_events("10", vec![listed]));
        assert_eq!(tracker.servers[0].events[0].interested, 9);
        assert!(!tracker.put_events("11", vec![]));
    }

    /// Connecting while a server is in an outage gives none of its
    /// channels: what was unread there read as nothing new once it was back.
    #[test]
    fn a_server_in_an_outage_keeps_what_is_unread_there() {
        // Never opened, so it has no read state.
        let read_state = json!({"entries": [], "partial": false, "version": 1});
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"},
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0,
                    "last_message_id": "700"}],
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024",
                    "position": 0}]}],
            "read_state": read_state,
        });
        let (mut tracker, _) =
            Tracker::from_ready_kept("1".into(), &ready, Default::default(), &[], None).unwrap();
        let earlier = tracker.snapshot().servers;
        assert!(earlier[0].channel("11").unwrap().marks.unread);
        let kept = tracker.kept_state();
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "unavailable": true}],
            "read_state": read_state,
        });
        let (mut tracker, _) =
            Tracker::from_ready_kept("1".into(), &ready, Default::default(), &earlier, Some(kept))
                .unwrap();
        tracker.keep_unavailable(&earlier);
        let server = &tracker.snapshot().servers[0];
        assert!(server.unavailable);
        assert!(server.channel("11").unwrap().marks.unread);
    }

    #[test]
    fn a_server_that_loses_its_boosts_loses_its_role_icons() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "premium_tier": 2}, "roles": [
                {"id": "20", "name": "Mods", "permissions": "0", "position": 2, "icon": "abc"},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let mine = ["20".to_owned()];
        assert!(tracker.servers[0].role_icon(&mine).is_some());
        tracker.apply(
            &Event::GuildUpdate,
            &json!({"id": "10", "name": "Test", "premium_tier": 1, "features": []}),
        );
        assert!(tracker.servers[0].role_icon(&mine).is_none());
        assert!(tracker.servers[0].group_role_icon("20").is_none());
        tracker.apply(
            &Event::GuildUpdate,
            &json!({"id": "10", "name": "Test", "premium_tier": 2, "features": ["ROLE_ICONS"]}),
        );
        assert!(tracker.servers[0].role_icon(&mine).is_some());
    }

    #[test]
    fn keeps_the_names_of_channels_discord_obfuscates() {
        let guild = |name: &str, flags: u64| {
            json!({"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "100", "name": "staff", "type": 4, "position": 0},
                {"id": "101", "name": name, "type": 2, "position": 0, "parent_id": "100",
                 "flags": flags},
                {"id": "102", "name": "___hidden___", "type": 0, "position": 1, "flags": 131072},
            ]})
        };
        let ready =
            |guild: Value| json!({"user": {"id": "1", "username": "me"}, "guilds": [guild]});
        let names = |tracker: &mut Tracker| {
            let server = &tracker.snapshot().servers[0];
            (
                server.channel_name("101").map(str::to_owned),
                server.channel_name("102").map(str::to_owned),
                server.categories["100"].name.clone(),
            )
        };
        let mut tracker = Tracker::from_ready(
            "1".into(),
            &ready(guild("Staff room", 0)),
            Default::default(),
        );
        let earlier = tracker.snapshot().servers;

        // Now hidden: Discord sends it with its placeholder and flag.
        let mut hidden = guild("___hidden___", 131_072);
        hidden["channels"][0]["name"] = json!("___hidden___");
        let mut tracker =
            Tracker::from_ready("1".into(), &ready(hidden.clone()), Default::default());
        tracker.keep_unavailable(&earlier);
        assert_eq!(
            names(&mut tracker),
            (
                Some("Staff room".into()),
                Some("___hidden___".into()),
                "staff".into()
            ),
            "names seen before stay; one never seen keeps the placeholder"
        );
        assert!(tracker.servers[0].channel("101").unwrap().obfuscated);

        // A GUILD_CREATE and a CHANNEL_UPDATE keep them too.
        tracker.apply(&Event::GuildCreate, &hidden);
        let mut update = hidden["channels"][1].clone();
        update["guild_id"] = json!("10");
        tracker.apply(&Event::ChannelUpdate, &update);
        assert_eq!(names(&mut tracker).0, Some("Staff room".into()));
    }

    #[test]
    fn keeps_servers_through_an_outage() {
        let guild = |id: &str, name: &str| {
            json!({"id": id, "properties": {"name": name}, "channels": [
                {"id": format!("{id}1"), "name": "general", "type": 0, "position": 0},
            ]})
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [guild("10", "Test"), guild("20", "Other")],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let listed = |tracker: &mut Tracker| -> Vec<(String, bool, usize)> {
            let mut servers: Vec<_> = tracker
                .snapshot()
                .servers
                .iter()
                .map(|server| {
                    let channels = server.text_channels.len();
                    (server.name.clone(), server.unavailable, channels)
                })
                .collect();
            servers.sort();
            servers
        };

        tracker.apply(
            &Event::GuildDelete,
            &json!({"id": "10", "unavailable": true}),
        );
        assert_eq!(
            listed(&mut tracker),
            [("Other".into(), false, 1), ("Test".into(), true, 1)],
            "an outage keeps the server as last known"
        );
        // READY in the outage gives only its id; what was shown stays.
        let earlier = tracker.snapshot().servers;
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "unavailable": true}, guild("20", "Other")],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.keep_unavailable(&earlier);
        assert_eq!(
            listed(&mut tracker),
            [("Other".into(), false, 1), ("Test".into(), true, 1)]
        );

        tracker.apply(&Event::GuildCreate, &guild("10", "Test"));
        assert_eq!(
            listed(&mut tracker),
            [("Other".into(), false, 1), ("Test".into(), false, 1)],
            "it's back with its GUILD_CREATE"
        );

        // Without `unavailable`, this account left the server.
        tracker.apply(&Event::GuildDelete, &json!({"id": "10"}));
        assert_eq!(listed(&mut tracker), [("Other".into(), false, 1)]);
    }

    #[test]
    fn members_coming_and_going_are_counted_and_leave_voice_at_once() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "member_count": 5,
                "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "1049600"}],
                "channels": [{"id": "12", "name": "Lounge", "type": 2, "position": 0}]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let count = |tracker: &mut Tracker| tracker.snapshot().servers[0].server.member_count;
        assert_eq!(count(&mut tracker), Some(5));
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "channel_id": "12", "user_id": "2", "session_id": "a"}),
        );
        assert_eq!(tracker.voice_channel_of("10", "2"), Some("12"));
        // Carol joins.
        let carol =
            json!({"guild_id": "10", "user": {"id": "3", "username": "carol"}, "roles": []});
        assert!(tracker.apply(&Event::GuildMemberAdd, &carol));
        assert_eq!(count(&mut tracker), Some(6));
        assert!(tracker.read_names().knows_member("10", "3"));
        // Bob, in voice, leaves the server: gone from its call and its count,
        // and the snapshot goes out with it.
        assert!(tracker.apply(
            &Event::GuildMemberRemove,
            &json!({"guild_id": "10", "user": {"id": "2", "username": "bob"}}),
        ));
        assert_eq!(count(&mut tracker), Some(5));
        assert_eq!(tracker.voice_channel_of("10", "2"), None);
        // This account's own joining comes counted with its GUILD_CREATE.
        tracker.apply(
            &Event::GuildMemberAdd,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": []}),
        );
        assert_eq!(count(&mut tracker), Some(5));
        // The list everyone reads gives Discord's own count, which stands.
        assert!(tracker.apply(
            &Event::GuildMemberListUpdate,
            &json!({"guild_id": "10", "id": "everyone", "member_count": 40, "ops": []}),
        ));
        assert_eq!(count(&mut tracker), Some(40));
        // A channel's list with fewer readers doesn't count the server.
        tracker.apply(
            &Event::GuildMemberListUpdate,
            &json!({"guild_id": "10", "id": "3007946959", "member_count": 3, "ops": []}),
        );
        assert_eq!(count(&mut tracker), Some(40));
    }

    #[test]
    fn a_pending_member_is_marked_until_it_completes_the_servers_steps() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "1024"}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}]}],
            "merged_members": [[{"user_id": "1", "roles": [], "pending": true}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let server = tracker.snapshot().servers[0].clone();
        assert!(server.my_pending);
        // The copy that carries it is kept while it lasts.
        assert!(Arc::ptr_eq(
            &server.server,
            &tracker.snapshot().servers[0].server
        ));
        // Someone else's member says nothing of this account's.
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "2"}, "roles": [], "pending": false}),
        );
        assert!(tracker.snapshot().servers[0].my_pending);
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": [], "pending": false}),
        );
        assert!(!tracker.snapshot().servers[0].my_pending);
    }

    #[test]
    fn a_timeout_leaves_this_account_reading_until_it_ends() {
        let now = now_ms() / 1000 * 1000;
        let iso = |ms: u64| {
            chrono::DateTime::from_timestamp_millis(ms as i64)
                .unwrap()
                .to_rfc3339()
        };
        let until = now + 3_600_000;
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                // Viewing, sending and connecting.
                "roles": [{"id": "10", "permissions": "1051648"}],
                "channels": [
                    {"id": "11", "name": "general", "type": 0, "position": 0},
                    {"id": "12", "name": "Lounge", "type": 2, "position": 1},
                ]}],
            "merged_members": [[{"user_id": "1", "roles": [],
                "communication_disabled_until": iso(until)}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let snapshot = tracker.snapshot();
        let server = &snapshot.servers[0];
        assert_eq!(
            server.my_timeout,
            Some(ready::Timeout {
                user: "1".into(),
                until
            })
        );
        let access = |server: &MarkedServer| {
            server
                .text_channels()
                .chain(server.voice_channels())
                .map(|channel| channel.marks.access)
                .collect::<Vec<_>>()
        };
        assert_eq!(access(server), [ready::Access::Locked; 2]);
        // The copy that carries the timeout is kept while it lasts.
        assert_eq!(&tracker.snapshot().servers[0], server);
        assert!(Arc::ptr_eq(
            &server.server,
            &tracker.snapshot().servers[0].server
        ));
        assert_eq!(tracker.next_quiet(now), Some(until), "published again then");

        // Once it ends, what it took comes back.
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": [],
                "communication_disabled_until": iso(now - 1000)}),
        );
        let snapshot = tracker.snapshot();
        let server = &snapshot.servers[0];
        assert_eq!(server.my_timeout, None);
        assert_eq!(access(server), [ready::Access::Join; 2]);
        assert_eq!(tracker.next_quiet(now), None);
    }

    #[test]
    fn a_sync_of_threads_takes_away_those_gone_from_its_channels() {
        let thread = |id: &str, parent: &str, archived: bool| {
            json!({"id": id, "type": 11, "name": id, "parent_id": parent, "guild_id": "10",
                "thread_metadata": {"archived": archived, "locked": false}})
        };
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "0"}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0},
                    {"id": "12", "name": "other", "type": 0, "position": 1}],
                "threads": []}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        for known in [
            thread("300", "11", false),
            thread("301", "11", false),
            thread("302", "11", true),
            thread("303", "12", false),
        ] {
            tracker.apply(&Event::ThreadCreate, &known);
        }
        let left = |tracker: &mut Tracker| {
            let mut ids: Vec<String> = tracker.snapshot().servers[0]
                .threads
                .iter()
                .map(|thread| thread.id.clone())
                .collect();
            ids.sort();
            ids
        };
        assert_eq!(left(&mut tracker), ["300", "301", "302", "303"]);
        let mut sync = json!({"guild_id": "10", "members": [], "channel_ids": ["11"],
            "threads": [thread("301", "11", false)]});
        tracker.apply(&Event::ThreadListSync, &sync);
        assert_eq!(left(&mut tracker), ["301", "302", "303"]);
        // A channel with no active thread left.
        tracker.apply(
            &Event::ThreadListSync,
            &json!({"guild_id": "10", "channel_ids": ["12"], "threads": [], "members": []}),
        );
        assert_eq!(left(&mut tracker), ["301", "302"]);
        // Without the channels, it's the whole server's.
        tracker.apply(&Event::ThreadCreate, &thread("304", "12", false));
        sync["channel_ids"] = json!(null);
        tracker.apply(&Event::ThreadListSync, &sync);
        assert_eq!(left(&mut tracker), ["301", "302"]);
    }

    #[test]
    fn keeps_what_a_list_of_threads_shows_of_each() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "0"}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}],
                "threads": []}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        // Subscribing syncs the server's active threads with their newest
        // messages, whose authors' names are learnt.
        let sync = json!({"guild_id": "10",
            "threads": [{"id": "300", "type": 11, "name": "Book club", "parent_id": "11",
                "guild_id": "10", "last_message_id": "350", "member_count": 2,
                "member_ids_preview": ["2", "3"],
                "thread_metadata": {"archived": false, "locked": false}}],
            "members": [],
            "most_recent_messages": [{"id": "350", "channel_id": "300", "type": 0,
                "content": "Chapter 3 by Friday?",
                "author": {"id": "2", "username": "bob", "global_name": "Bob"}}]});
        assert!(tracker.apply(&Event::ThreadListSync, &sync));
        let details = |tracker: &mut Tracker| {
            tracker.snapshot().servers[0].threads[0]
                .thread
                .as_deref()
                .unwrap()
                .clone()
        };
        let known = details(&mut tracker);
        assert_eq!((known.last_message, known.members), (350, 2));
        assert_eq!(known.member_preview, ["2", "3"]);
        let recent = known.recent.unwrap();
        assert_eq!(
            (recent.author.as_str(), recent.content.as_str()),
            ("2", "Chapter 3 by Friday?")
        );
        assert_eq!(tracker.names.read().unwrap().user_name("2"), Some("Bob"));

        // A later message is its newest; someone else joining changes its count.
        let message = json!({"id": "360", "channel_id": "300", "guild_id": "10", "type": 0,
            "content": "Yes", "author": {"id": "3", "username": "carol"}});
        assert!(tracker.apply(&Event::MessageCreate, &message));
        let joined = json!({"id": "300", "guild_id": "10", "member_count": 3,
            "added_members": [{"user_id": "4"}], "removed_member_ids": []});
        assert!(tracker.apply(&Event::ThreadMembersUpdate, &joined));
        assert!(
            !tracker.apply(&Event::ThreadMembersUpdate, &joined),
            "nothing changed"
        );
        let known = details(&mut tracker);
        assert_eq!((known.last_message, known.members), (360, 3));
        assert!(!known.joined);
        assert_eq!(known.recent.unwrap().content, "Yes");
        // An update without its newest message keeps it.
        let update = json!({"id": "300", "type": 11, "name": "Book club!", "parent_id": "11",
            "guild_id": "10", "last_message_id": "350",
            "thread_metadata": {"archived": false, "locked": false}});
        assert!(tracker.apply(&Event::ThreadUpdate, &update));
        let known = details(&mut tracker);
        assert_eq!(known.last_message, 360);
        assert_eq!(known.member_preview, ["2", "3"]);
    }

    #[test]
    fn a_thread_goes_quiet_after_its_archive_duration_without_activity() {
        use crate::message::snowflake_at;
        let now = now_ms() / 1000 * 1000;
        let hour = 3_600_000;
        let iso = |ms: u64| {
            chrono::DateTime::from_timestamp_millis(ms as i64)
                .unwrap()
                .to_rfc3339()
        };
        let thread = |id: u64, last: u64, opened: u64| {
            json!({"id": id.to_string(), "type": 11, "name": "Plans", "parent_id": "11",
                "guild_id": "10", "last_message_id": last.to_string(),
                "thread_metadata": {"archived": false, "locked": false,
                    "auto_archive_duration": 1440, "archive_timestamp": iso(opened)},
                "member": {"join_timestamp": iso(opened), "flags": 0}})
        };
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "1"},
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}],
                "threads": [
                    // Its last message was two days ago.
                    thread(snowflake_at(now - 72 * hour), snowflake_at(now - 48 * hour), now - 72 * hour),
                    // Opened again an hour ago, a day after its last message.
                    thread(snowflake_at(now - 96 * hour), snowflake_at(now - 25 * hour), now - hour),
                ]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let quiet = |tracker: &mut Tracker| -> Vec<bool> {
            tracker.snapshot().servers[0]
                .threads()
                .map(|thread| thread.marks.quiet)
                .collect()
        };
        assert_eq!(quiet(&mut tracker), [true, false]);
        // The one opened again goes quiet a day after.
        assert_eq!(tracker.next_quiet(now), Some(now + 23 * hour));

        // A message wakes the quiet one for another day.
        let id = snowflake_at(now - 72 * hour).to_string();
        let message = snowflake_at(now).to_string();
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": message, "channel_id": id, "guild_id": "10", "author": {"id": "2"}}),
        );
        assert_eq!(quiet(&mut tracker), [false, false]);
        assert_eq!(tracker.next_quiet(now), Some(now + 23 * hour));
    }

    #[test]
    fn a_media_channel_lists_as_a_forum() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "1"},
                "channels": [{"id": "16", "name": "mods", "type": 16, "position": 0}]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let channels = &tracker.servers[0].text_channels;
        assert_eq!(channels.len(), 1);
        assert!(channels[0].forum.is_some());
    }

    #[test]
    fn a_forum_posts_first_message_isnt_a_reply() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "1"},
                "channels": [{"id": "15", "name": "ideas", "type": 15, "position": 0}]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let post = json!({"id": "600", "type": 11, "name": "Idea", "parent_id": "15",
            "guild_id": "10", "owner_id": "2", "message_count": 0,
            "thread_metadata": {"archived": false, "locked": false}});
        assert!(tracker.apply(&Event::ThreadCreate, &post));
        let message = |id: &str| {
            json!({"id": id, "type": 0, "channel_id": "600", "guild_id": "10",
                   "author": {"id": "2"}, "content": "An idea"})
        };
        let counted = |tracker: &Tracker| {
            let details = tracker.servers[0].threads[0].thread.as_deref().unwrap();
            (details.messages, details.last_message)
        };
        // Its first message has its id: the newest, but not a reply.
        tracker.apply(&Event::MessageCreate, &message("600"));
        assert_eq!(counted(&tracker), (0, 600));
        tracker.apply(&Event::MessageCreate, &message("601"));
        assert_eq!(counted(&tracker), (1, 601));
        tracker.apply(&Event::MessageDelete, &message("600"));
        assert_eq!(counted(&tracker).0, 1);
    }

    #[test]
    fn follows_threads_this_account_is_in_and_views() {
        let may = (ready::permission::VIEW_CHANNEL
            | ready::permission::SEND_MESSAGES
            | ready::permission::SEND_MESSAGES_IN_THREADS)
            .to_string();
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": may}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}],
                "threads": [{"id": "300", "type": 11, "name": "Plans", "parent_id": "11",
                    "guild_id": "10", "last_message_id": "350", "message_count": 2,
                    "thread_metadata": {"archived": false, "locked": false},
                    "member": {"join_timestamp": "2026-01-01T00:00:00+00:00", "flags": 0}}]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let threads = |tracker: &mut Tracker| -> Vec<(String, bool, ready::Access, bool, u64)> {
            tracker.snapshot().servers[0]
                .threads()
                .map(|thread| {
                    let details = thread.thread.as_deref().unwrap();
                    (
                        thread.id.clone(),
                        details.joined,
                        thread.marks.access,
                        thread.marks.unread,
                        details.messages,
                    )
                })
                .collect()
        };
        use ready::Access::{Hidden, Join, Locked};
        // Read up to when it joined.
        assert_eq!(
            threads(&mut tracker),
            [("300".into(), true, Join, false, 2)]
        );

        // Someone else's thread is known, the newest first, without this
        // account in it; its messages count, but not its first.
        let made = json!({"id": "400", "type": 11, "name": "Later", "parent_id": "11",
            "guild_id": "10", "owner_id": "2", "thread_metadata": {"archived": false, "locked": false}});
        assert!(tracker.apply(&Event::ThreadCreate, &made));
        let message = |channel: &str, id: &str, kind: u64| {
            json!({"id": id, "type": kind, "channel_id": channel, "guild_id": "10",
                   "author": {"id": "2"}, "content": "hi"})
        };
        tracker.apply(
            &Event::MessageCreate,
            &message("400", "1500000000000000000", 21),
        );
        tracker.apply(
            &Event::MessageCreate,
            &message("400", "1500000000000000001", 0),
        );
        tracker.apply(
            &Event::MessageCreate,
            &message("300", "1500000000000000002", 0),
        );
        assert_eq!(
            threads(&mut tracker),
            [
                ("400".into(), false, Join, true, 1),
                ("300".into(), true, Join, true, 3),
            ]
        );

        // Joining and leaving it, as Discord tells this account.
        let members = |added: Value, removed: Value| {
            json!({"id": "400", "guild_id": "10", "member_count": 2,
                   "added_members": added, "removed_member_ids": removed})
        };
        tracker.apply(
            &Event::ThreadMembersUpdate,
            &members(
                json!([{"user_id": "1", "flags": 0, "muted": true}]),
                json!([]),
            ),
        );
        let joined = tracker.servers[0].threads[0].thread.clone().unwrap();
        assert!(joined.joined && joined.mute.muted);
        // An update without the member keeps it.
        let locked = json!({"id": "400", "type": 11, "name": "Later", "parent_id": "11",
            "guild_id": "10", "thread_metadata": {"archived": false, "locked": true}});
        tracker.apply(&Event::ThreadUpdate, &locked);
        assert_eq!(
            threads(&mut tracker)[0],
            ("400".into(), true, Locked, false, 1)
        );
        tracker.apply(
            &Event::ThreadMembersUpdate,
            &members(json!([]), json!(["1"])),
        );
        assert!(
            !tracker.servers[0].threads[0]
                .thread
                .as_ref()
                .unwrap()
                .joined
        );

        // A private thread it isn't in stays hidden.
        let private = json!({"id": "500", "type": 12, "name": "Secret", "parent_id": "11",
            "guild_id": "10", "thread_metadata": {"archived": false, "locked": false}});
        tracker.put_thread("10", &private);
        assert_eq!(threads(&mut tracker)[0].2, Hidden);

        // Viewing a thread lists it, so what lists changes.
        assert!(tracker.view("10", Some("400")));
        assert_eq!(tracker.snapshot().viewing, ["400"]);
        assert_eq!(tracker.listed_channel("10", "400".into()), "11");
        assert!(tracker.view("10", Some("11")));
        assert!(!tracker.view("10", Some("11")));
        // Or beside it.
        assert!(tracker.beside(Some("400")));
        assert_eq!(tracker.snapshot().viewing, ["11", "400"]);
        assert!(tracker.beside(None));

        // Its channel takes its threads along when deleted.
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "11", "guild_id": "10", "type": 0}),
        );
        assert!(threads(&mut tracker).is_empty());
    }

    #[test]
    fn a_voice_channel_a_bot_makes_and_deletes_shows_and_goes_at_once() {
        // A join to create bot: Dave joins Create, the bot makes his room,
        // moves him there and gives it a status; once he leaves, it goes.
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "position": 0,
                           "permissions": (ready::permission::VIEW_CHANNEL
                                           | ready::permission::CONNECT).to_string()}],
                "channels": [
                    {"id": "100", "name": "Voice", "type": 4, "position": 0},
                    {"id": "101", "name": "Create", "type": 2, "position": 0, "parent_id": "100"},
                ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let dave = |channel: Value| {
            json!({"guild_id": "10", "user_id": "4", "channel_id": channel, "session_id": "s",
                   "member": {"user": {"id": "4", "username": "dave"}, "roles": []}})
        };
        let shown = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let rooms: Vec<(String, ready::Access, Vec<String>, Option<String>)> = snapshot.servers
                [0]
            .voice_channels()
            .map(|channel| {
                (
                    channel.name.clone(),
                    channel.marks.access,
                    snapshot
                        .voice
                        .get(&channel.id)
                        .into_iter()
                        .flatten()
                        .map(|member| member.user_id.clone())
                        .collect(),
                    snapshot
                        .voice_status
                        .get(&channel.id)
                        .map(|status| status.to_string()),
                )
            })
            .collect();
            rooms
        };
        assert!(tracker.apply(&Event::VoiceStateUpdate, &dave(json!("101"))));
        let made = json!({"id": "102", "guild_id": "10", "name": "Dave's Channel", "type": 2,
            "position": 1, "parent_id": "100", "user_limit": 0, "permission_overwrites": [
                {"id": "4", "type": 1, "allow": ready::permission::MANAGE_CHANNELS.to_string(),
                 "deny": "0"}]});
        assert!(tracker.apply(&Event::ChannelCreate, &made));
        assert!(tracker.apply(&Event::VoiceStateUpdate, &dave(json!("102"))));
        assert!(tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "102", "guild_id": "10", "status": "Chilling"}),
        ));
        use ready::Access::Join;
        assert_eq!(
            shown(&mut tracker),
            [
                ("Create".into(), Join, vec![], None),
                (
                    "Dave's Channel".into(),
                    Join,
                    vec!["4".into()],
                    Some("Chilling".into())
                ),
            ]
        );
        // Deleted with Dave still in it, it takes him and its status along,
        // before his voice state says he left.
        assert!(tracker.apply(&Event::ChannelDelete, &made));
        assert_eq!(shown(&mut tracker), [("Create".into(), Join, vec![], None)]);
        let snapshot = tracker.snapshot();
        assert!(snapshot.voice_status.is_empty());
        assert!(snapshot.voice.is_empty());
    }
}
