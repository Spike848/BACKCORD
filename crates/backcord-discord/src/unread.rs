//! Which channels have unread messages and mentions, kept the way Discord's
//! clients keep it: Discord stores only the last read message per channel,
//! and clients compare it with each channel's last message themselves.
//! See <https://docs.discord.food/topics/read-state>.

#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use serde_json::Value;

use crate::{
    event::Event,
    message::{iso_ms, snowflake_at},
    notifications::{Level, Notifications},
    ready::{Access, Channel, PRIVATE, Thread},
};

/// Unread Count Badge: whether channels' marks count their unread
/// messages. Off, nothing is counted.
#[cfg(not(test))]
static COUNTS: AtomicBool = AtomicBool::new(false);

// Each test has its own, as tests run side by side.
#[cfg(test)]
thread_local! {
    static COUNTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Turns Unread Count Badge's counting on or off.
pub fn set_counts(on: bool) {
    #[cfg(not(test))]
    COUNTS.store(on, Ordering::Relaxed);
    #[cfg(test)]
    COUNTS.set(on);
}

/// Whether Unread Count Badge counts.
#[cfg(not(test))]
pub fn counts() -> bool {
    COUNTS.load(Ordering::Relaxed)
}

#[cfg(test)]
pub fn counts() -> bool {
    COUNTS.get()
}

/// How many written messages came in a channel after the last one read,
/// as the gateway brought them while counting was on. Discord doesn't say
/// how many a channel's unread messages are, only up to where it was read,
/// so a channel already unread before the first counted has `more`, and so
/// has one with messages Discord told of without sending them.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Count {
    pub messages: u32,
    pub more: bool,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct Read {
    /// The last read message's snowflake.
    last: u64,
    mentions: u64,
}

/// The cache keeps it beside the account (see [`crate::service::ClientState`]),
/// so a READY that sends only the read states and settings that changed
/// is merged into what BACKCORD had.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Unreads {
    /// Each channel's newest message.
    last_messages: HashMap<String, u64>,
    reads: HashMap<String, Read>,
    /// When this account joined each server, as a snowflake. Channels it never
    /// read count as read up to then, as in Discord's clients.
    joined: HashMap<String, u64>,
    /// Notification settings by server, [`PRIVATE`] for DMs; each shared
    /// with the snapshots that publish it until Discord changes it.
    settings: HashMap<String, Arc<Notifications>>,
    /// Each server's default notification level, for accounts that kept it.
    default_levels: HashMap<String, Level>,
    /// Channels read but for messages from people silenced
    /// ([`crate::notify_rules`]), by id: the message read up to when the
    /// first came, and the newest of them. Such a channel stays read while
    /// it's still read up to there and has nothing newer.
    quiet: HashMap<String, (u64, u64)>,
    /// Mentions Anti Ping let through, by channel, since it was last read:
    /// those that show while it hides the server's others
    /// ([`crate::notify_rules`]).
    #[serde(skip)]
    pinged: HashMap<String, u64>,
    /// The channels with a read state that Discord marks as a server's or a
    /// thread, so no DM; none until Discord sent every read state, as with a
    /// cache from before they were kept.
    in_servers: Option<HashSet<u64>>,
    /// Unread Count Badge's counts, by channel, while it's on; never kept.
    #[serde(skip)]
    counts: HashMap<String, Count>,
    /// Whether the message being taken in is from someone blocked or ignored.
    #[serde(skip)]
    pub hushed: bool,
}

/// Discord sends some lists as `{"entries": [...]}` with versioning capabilities.
fn entries(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .as_array()
        .or_else(|| value["entries"].as_array())
        .into_iter()
        .flatten()
}

fn snowflake(value: &Value) -> Option<u64> {
    value.as_str()?.parse().ok()
}

// Now, in Unix milliseconds, for whether a mute is still in force.
use crate::service::now_ms as now;

impl Unreads {
    pub fn from_ready(ready: &Value) -> Self {
        Self::from_ready_with(ready, None)
    }

    /// The unread state READY gives, over `kept`, what BACKCORD had when it
    /// identified: read states and settings READY marks `partial` are only
    /// those that changed since the versions BACKCORD sent, and partial
    /// servers carry only their channels' new messages, in
    /// `channel_updates`. Whole ones replace what was kept.
    pub fn from_ready_with(ready: &Value, kept: Option<Self>) -> Self {
        let mut unreads = kept.unwrap_or_default();
        // Where the channels with a tally were read to, which the tally is
        // since.
        let tallied: Vec<(String, u64)> = unreads
            .counts
            .keys()
            .chain(unreads.pinged.keys())
            .map(|channel| (channel.clone(), unreads.read_to(channel)))
            .collect();
        if ready["read_state"]["partial"] != true {
            unreads.reads.clear();
            unreads.in_servers = Some(HashSet::new());
        }
        if ready["user_guild_settings"]["partial"] != true {
            unreads.settings.clear();
        }
        for guild in ready["guilds"].as_array().into_iter().flatten() {
            unreads.learn_server(guild);
        }
        for channel in ready["private_channels"].as_array().into_iter().flatten() {
            unreads.learn_channel(channel);
        }
        for read in entries(&ready["read_state"]) {
            // Other read state types track features, not messages.
            if read["read_state_type"].as_u64().unwrap_or(0) != 0 {
                continue;
            }
            if let Some(channel) = read["id"].as_str() {
                // IS_GUILD_CHANNEL and IS_THREAD.
                if read["flags"].as_u64().unwrap_or_default() & 3 != 0
                    && let Ok(id) = channel.parse()
                    && let Some(in_servers) = &mut unreads.in_servers
                {
                    in_servers.insert(id);
                }
                unreads.reads.insert(
                    channel.to_owned(),
                    Read {
                        last: snowflake(&read["last_message_id"]).unwrap_or_default(),
                        mentions: read["mention_count"].as_u64().unwrap_or_default(),
                    },
                );
            }
        }
        for settings in entries(&ready["user_guild_settings"]) {
            unreads.learn_settings(settings);
        }
        // Read elsewhere, or marked unread, while disconnected.
        for (channel, was) in tallied {
            if unreads.read_to(&channel) != was {
                unreads.counts.remove(&channel);
                unreads.pinged.remove(&channel);
            }
        }
        unreads
    }

    /// Where a channel's own read state says it was read to; 0 without one.
    fn read_to(&self, channel: &str) -> u64 {
        self.reads.get(channel).map_or(0, |read| read.last)
    }

    /// A channel object's newest message. One past those that came leaves
    /// messages uncounted.
    pub fn learn_channel(&mut self, channel: &Value) {
        if let (Some(id), Some(last)) = (
            channel["id"].as_str(),
            snowflake(&channel["last_message_id"]),
        ) {
            if last > self.last_message(id)
                && let Some(count) = self.counts.get_mut(id)
            {
                count.more = true;
            }
            self.newer(id, last);
        }
    }

    /// A thread's newest message, and with this account's thread member,
    /// that it read the thread up to when it joined, as a thread it never
    /// opened has no read state.
    pub fn learn_thread(&mut self, thread: &Value) {
        self.learn_channel(thread);
        if let Some(id) = thread["id"].as_str() {
            self.joined_thread(id, &thread["member"]);
        }
    }

    /// This account's thread member in `thread`: it read the thread up to
    /// when it joined, unless it read further.
    pub fn joined_thread(&mut self, thread: &str, member: &Value) {
        if let Some(joined) = member["join_timestamp"].as_str().and_then(iso_ms) {
            self.reads.entry(thread.to_owned()).or_insert(Read {
                last: snowflake_at(joined),
                mentions: 0,
            });
        }
    }

    /// A guild object's channels and threads, and its default
    /// notification level.
    fn learn_server(&mut self, guild: &Value) {
        for channel in guild["channels"].as_array().into_iter().flatten() {
            self.learn_channel(channel);
        }
        for thread in guild["threads"].as_array().into_iter().flatten() {
            self.learn_thread(thread);
        }
        // A partial server's channels with messages newer than the
        // `highest_last_message_id` BACKCORD identified with.
        for channel in guild["channel_updates"].as_array().into_iter().flatten() {
            self.learn_channel(channel);
        }
        let level = Level::from(&guild["properties"]["default_message_notifications"])
            .or_else(|| Level::from(&guild["default_message_notifications"]));
        if let (Some(id), Some(level)) = (guild["id"].as_str(), level) {
            self.default_levels.insert(id.to_owned(), level);
        }
    }

    /// This account's member object in a server, for when it joined.
    pub fn learn_own_member(&mut self, guild: &str, member: &Value) {
        if let Some(joined) = member["joined_at"].as_str().and_then(iso_ms) {
            self.joined.insert(guild.to_owned(), snowflake_at(joined));
        }
    }

    /// A server's settings, or with no server, those of DMs.
    fn learn_settings(&mut self, value: &Value) {
        let guild = value["guild_id"].as_str().unwrap_or(PRIVATE);
        let settings = Notifications::read(value);
        // Discord sends the settings again with the read state; what didn't
        // change stays shared.
        if self
            .settings
            .get(guild)
            .is_none_or(|known| **known != settings)
        {
            self.settings.insert(guild.to_owned(), Arc::new(settings));
        }
    }

    /// This account's notification settings for a server, or with
    /// [`PRIVATE`] its DMs; none until Discord sends them.
    pub fn settings(&self, guild: &str) -> Option<&Arc<Notifications>> {
        self.settings.get(guild)
    }

    /// The soonest end of a mute in force, in Unix milliseconds, when what
    /// shows muted changes by itself.
    pub fn next_mute_end(&self) -> Option<u64> {
        let now = now();
        self.settings
            .values()
            .filter_map(|settings| settings.next_end(now))
            .min()
    }

    /// The newest message BACKCORD knows of in any of `channels`, or 0.
    pub fn newest_of<'a>(&self, channels: impl IntoIterator<Item = &'a str>) -> u64 {
        channels
            .into_iter()
            .filter_map(|channel| self.last_messages.get(channel))
            .copied()
            .max()
            .unwrap_or_default()
    }

    /// Forgets the newest messages of channels `known` doesn't hold and that
    /// have no read state: deleted ones, and threads no longer listed, as a
    /// whole READY would leave them out.
    pub fn retain_channels(&mut self, known: impl Fn(&str) -> bool) {
        let reads = &self.reads;
        self.last_messages
            .retain(|channel, _| known(channel) || reads.contains_key(channel));
        let last_messages = &self.last_messages;
        self.quiet
            .retain(|channel, _| last_messages.contains_key(channel));
    }

    fn newer(&mut self, channel: &str, message: u64) {
        let last = self.last_messages.entry(channel.to_owned()).or_default();
        *last = (*last).max(message);
    }

    /// Applies a gateway event; returns whether unread state may have changed.
    /// `roles` gives this account's roles by server, for role mentions.
    pub fn apply(
        &mut self,
        event: &Event,
        data: &Value,
        me: &str,
        roles: &HashMap<String, Vec<String>>,
    ) -> bool {
        match event {
            // An answer only this account sees isn't in the channel's
            // history, so it's neither unread nor read up to.
            Event::MessageCreate
                if data["flags"].as_u64().unwrap_or_default() & crate::message::EPHEMERAL != 0 =>
            {
                false
            }
            Event::MessageCreate => {
                let (Some(channel), Some(id)) =
                    (data["channel_id"].as_str(), snowflake(&data["id"]))
                else {
                    return false;
                };
                let guild = data["guild_id"].as_str().unwrap_or(PRIVATE);
                let before = self.state(guild, channel);
                let author = data["author"]["id"].as_str().unwrap_or_default();
                let read_to = self.read_state(guild, channel).last;
                self.newer(channel, id);
                if author != me && crate::notify_rules::silenced(author) {
                    // Someone silenced: neither unread nor a mention.
                    if !before.0 {
                        self.quiet.insert(channel.to_owned(), (read_to, id));
                    }
                    return before != self.state(guild, channel);
                }
                self.quiet.remove(channel);
                let mut counted = false;
                // A poll's result comes in its maker's name, unread as any other.
                if author == me && data["type"] != 46 {
                    // Sending reads the channel.
                    self.pinged.remove(channel);
                    self.reads.insert(
                        channel.to_owned(),
                        Read {
                            last: id,
                            mentions: 0,
                        },
                    );
                    self.counts.remove(channel);
                } else {
                    if guild == PRIVATE {
                        // A DM without a read state of its own was read up to
                        // its newest message before this one.
                        self.reads.entry(channel.to_owned()).or_insert(Read {
                            last: read_to,
                            mentions: 0,
                        });
                    }
                    if author != me
                        && !self.hushed
                        && (guild == PRIVATE || self.mentions_me(guild, data, me, roles.get(guild)))
                    {
                        // Every message in a DM counts as a mention, as in Discord.
                        // A channel without a read state of its own was read
                        // up to where it was before this message: for a DM,
                        // its newest one then, not the start.
                        self.reads
                            .entry(channel.to_owned())
                            .or_insert(Read {
                                last: read_to,
                                mentions: 0,
                            })
                            .mentions += 1;
                        let rules = crate::notify_rules::current();
                        if guild != PRIVATE
                            && rules.hides_pings(guild)
                            && !rules.quiets_ping(Some(guild), author)
                        {
                            *self.pinged.entry(channel.to_owned()).or_default() += 1;
                        }
                    }
                    if counts() && crate::message::written(data["type"].as_u64().unwrap_or(0)) {
                        let count = self.counts.entry(channel.to_owned()).or_insert(Count {
                            messages: 0,
                            more: before.0,
                        });
                        count.messages = count.messages.saturating_add(1);
                        counted = true;
                    } else if !counts() {
                        // Uncounted while the badge is off: a count kept
                        // from before would read as exact once it's back on.
                        self.counts.remove(channel);
                    }
                }
                counted || before != self.state(guild, channel)
            }
            Event::MessageAck => {
                let (Some(channel), Some(id)) =
                    (data["channel_id"].as_str(), snowflake(&data["message_id"]))
                else {
                    return false;
                };
                // The echo of an older ack: only Mark Unread moves back.
                if data["manual"] != true
                    && self.reads.get(channel).is_some_and(|read| id <= read.last)
                {
                    return false;
                }
                // Read on elsewhere, only messages from people silenced may
                // still come after it.
                if data["manual"] == true {
                    self.quiet.remove(channel);
                }
                self.pinged.remove(channel);
                self.reads.insert(
                    channel.to_owned(),
                    Read {
                        last: id,
                        mentions: data["mention_count"].as_u64().unwrap_or_default(),
                    },
                );
                self.counts.remove(channel);
                true
            }
            Event::ChannelCreate | Event::ChannelUpdate => {
                self.learn_channel(data);
                true
            }
            Event::ThreadCreate | Event::ThreadUpdate => {
                self.learn_thread(data);
                // A new post is a forum's newest message, as Discord counts
                // it; elsewhere the notice in the channel comes after.
                if data["newly_created"] == true
                    && data["type"] != 12
                    && let (Some(parent), Some(id)) =
                        (data["parent_id"].as_str(), snowflake(&data["id"]))
                {
                    self.newer(parent, id);
                    if data["owner_id"] == me && self.last_message(parent) == id {
                        // Posting reads the forum, as sending does a channel.
                        self.quiet.remove(parent);
                        self.pinged.remove(parent);
                        self.counts.remove(parent);
                        self.reads.insert(
                            parent.to_owned(),
                            Read {
                                last: id,
                                mentions: 0,
                            },
                        );
                    }
                }
                true
            }
            Event::ThreadListSync => {
                for thread in data["threads"].as_array().into_iter().flatten() {
                    self.learn_channel(thread);
                }
                for member in data["members"].as_array().into_iter().flatten() {
                    if let Some(thread) = member["id"].as_str() {
                        self.joined_thread(thread, member);
                    }
                }
                true
            }
            Event::ThreadMemberUpdate => {
                if let Some(thread) = data["id"].as_str() {
                    self.joined_thread(thread, data);
                }
                true
            }
            Event::GuildCreate => {
                self.learn_server(data);
                // Bot Accounts: a bot has no read states on Discord, so
                // what a server holds as it arrives counts as read.
                if crate::botlogin::active() {
                    // Only this server's: they arrive one by one, and
                    // going over every channel known each time would grow
                    // with the square of the servers.
                    let channels = ["channels", "threads", "channel_updates"]
                        .into_iter()
                        .filter_map(|list| data[list].as_array())
                        .flatten()
                        .filter_map(|channel| channel["id"].as_str());
                    for channel in channels {
                        if let Some(last) = self.last_messages.get(channel) {
                            self.reads.entry(channel.to_owned()).or_insert(Read {
                                last: *last,
                                mentions: 0,
                            });
                        }
                    }
                }
                true
            }
            Event::GuildUpdate => {
                self.learn_server(data);
                false
            }
            Event::UserGuildSettingsUpdate => {
                self.learn_settings(data);
                true
            }
            // Large servers send these instead of messages until subscribed.
            Event::PassiveUpdateV1 | Event::PassiveUpdateV2 => {
                let channels = data["channels"]
                    .as_array()
                    .or_else(|| data["updated_channels"].as_array());
                for channel in channels.into_iter().flatten() {
                    self.learn_channel(channel);
                }
                true
            }
            _ => false,
        }
    }

    /// Whether a new message should notify this account, following its notification
    /// settings as Discord's clients do. A DM notifies unless it's muted. In a server,
    /// the channel's level applies, else its category's, the account's for the server,
    /// then the server's default: every message, mentions only, or nothing. Muting a
    /// server, category or channel leaves only mentions. Only written messages notify:
    /// people's messages and replies, and apps' answers to their commands, but not joins,
    /// pins and the like. A thread's message follows `thread`'s own settings, else
    /// those of `place`, its channel, and only mentions notify from one this account
    /// isn't in, unless its channel is set to nothing; any other message's `place` is
    /// its channel. `category` is the channel's. Without `pings` (Anti Ping), a mention in a server
    /// notifies only where every message does.
    pub fn notifies(
        &self,
        message: &Value,
        me: &str,
        roles: &HashMap<String, Vec<String>>,
        (place, category, thread): (&str, Option<&str>, Option<&Thread>),
        pings: bool,
    ) -> bool {
        let kind = message["type"].as_u64().unwrap_or_default();
        if message["author"]["id"] == me || !crate::message::written(kind) {
            return false;
        }
        let Some(channel) = message["channel_id"].as_str() else {
            return false;
        };
        let now = now();
        let Some(guild) = message["guild_id"].as_str() else {
            return !self
                .settings
                .get(PRIVATE)
                .is_some_and(|settings| settings.channel_muted(channel, now));
        };
        let settings = self.settings.get(guild);
        let default = self.default_levels.get(guild).copied().unwrap_or_default();
        let placed = settings.map_or(default, |settings| settings.level(place, category, default));
        if thread.is_some_and(|thread| !thread.joined) {
            return placed != Level::Nothing
                && pings
                && self.mentions_me(guild, message, me, roles.get(guild));
        }
        let level = thread.and_then(|thread| thread.level).unwrap_or(placed);
        let muted = thread.is_some_and(|thread| thread.mute.active(now))
            || settings.is_some_and(|settings| {
                settings.mute.active(now)
                    || [Some(place), category]
                        .into_iter()
                        .flatten()
                        .any(|place| settings.channel_muted(place, now))
            });
        match level {
            Level::Nothing => false,
            Level::All if !muted => true,
            _ => pings && self.mentions_me(guild, message, me, roles.get(guild)),
        }
    }

    /// Whether a guild message pings this account, respecting its settings.
    fn mentions_me(
        &self,
        guild: &str,
        message: &Value,
        me: &str,
        roles: Option<&Vec<String>>,
    ) -> bool {
        let mut mentions = message["mentions"].as_array().into_iter().flatten();
        mentions.any(|user| user["id"] == me) || self.calls_on(guild, message, roles)
    }

    /// Whether a guild message pings this account through one of its `roles`
    /// or @everyone, respecting its settings.
    pub fn calls_on(&self, guild: &str, message: &Value, roles: Option<&Vec<String>>) -> bool {
        let settings = self.settings.get(guild);
        let everyone = message["mention_everyone"].as_bool().unwrap_or(false)
            && !settings.is_some_and(|settings| settings.suppress_everyone);
        let role = !settings.is_some_and(|settings| settings.suppress_roles)
            && message["mention_roles"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|role| roles.is_some_and(|roles| roles.iter().any(|mine| mine == role)));
        everyone || role
    }

    /// Whether a channel has unread messages, and how many mention this account.
    /// Messages from people silenced alone leave it read.
    fn state(&self, guild: &str, channel: &str) -> (bool, u64) {
        let last = self.last_message(channel);
        let read = self.read_state(guild, channel);
        let quiet = self
            .quiet
            .get(channel)
            .is_some_and(|&(from, newest)| read.last >= from && last <= newest);
        (
            last > read.last && !quiet,
            if quiet { 0 } else { read.mentions },
        )
    }

    fn read_state(&self, guild: &str, channel: &str) -> Read {
        self.reads.get(channel).copied().unwrap_or(Read {
            // Discord keeps a read state for each DM with messages to read,
            // so a DM without one is read.
            last: if guild == PRIVATE {
                self.last_message(channel)
            } else {
                self.joined.get(guild).copied().unwrap_or_default()
            },
            mentions: 0,
        })
    }

    /// The snowflake of the last message this account read in a channel, or 0.
    pub fn last_read(&self, guild: &str, channel: &str) -> u64 {
        self.read_state(guild, channel).last
    }

    /// The channels with a read state that `known` doesn't hold and that
    /// aren't marked as a server's, the last read first: closed DMs, among
    /// channels gone or left.
    pub fn unlisted(&self, known: impl Fn(&str) -> bool) -> Vec<String> {
        let mut found: Vec<_> = self
            .reads
            .iter()
            .filter(|(channel, _)| {
                !known(channel)
                    && channel.parse().is_ok_and(|id: u64| {
                        !self
                            .in_servers
                            .as_ref()
                            .is_some_and(|in_servers| in_servers.contains(&id))
                    })
            })
            .map(|(channel, read)| (std::cmp::Reverse(read.last), channel.clone()))
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(_, channel)| channel).collect()
    }

    /// Whether it knows which read states are a server's channels'.
    pub fn knows_servers(&self) -> bool {
        self.in_servers.is_some()
    }

    /// Whether this account has a read state of its own in a channel: it
    /// opened it, or for a thread, joined it.
    pub fn opened(&self, channel: &str) -> bool {
        self.reads.contains_key(channel)
    }

    /// A channel's newest message, or 0 when none is known.
    pub fn last_message(&self, channel: &str) -> u64 {
        self.last_messages.get(channel).copied().unwrap_or_default()
    }

    /// Marks a channel read up to its newest message. Returns that message's
    /// id when this changed anything, for acknowledging it on Discord.
    /// Messages from people silenced are read with the rest, as Discord's
    /// client reads them.
    pub fn mark_read(&mut self, guild: &str, channel: &str) -> Option<String> {
        let last = self.last_messages.get(channel).copied()?;
        let read = self.read_state(guild, channel);
        self.quiet.remove(channel);
        self.pinged.remove(channel);
        if last <= read.last && read.mentions == 0 {
            return None;
        }
        self.reads
            .insert(channel.to_owned(), Read { last, mentions: 0 });
        self.counts.remove(channel);
        Some(last.to_string())
    }

    /// A channel's unread messages as Unread Count Badge counted them;
    /// none while it's off.
    pub fn count(&self, channel: &str) -> Count {
        if !counts() {
            return Count::default();
        }
        self.counts.get(channel).copied().unwrap_or_default()
    }

    /// Marks a channel unread after `last`, with `mentions` of the messages
    /// after it calling on this account, as Mark Unread does.
    pub fn mark_unread(&mut self, channel: &str, last: u64, mentions: u64) {
        self.quiet.remove(channel);
        self.pinged.remove(channel);
        self.reads
            .insert(channel.to_owned(), Read { last, mentions });
        self.counts.remove(channel);
    }

    /// The last message read of a channel and the mentions after it, where
    /// there's a read state of it.
    pub fn read_mark(&self, channel: &str) -> Option<(u64, u64)> {
        let read = self.reads.get(channel)?;
        Some((read.last, read.mentions))
    }

    /// Whether the notification settings keep @everyone and @here, and role
    /// mentions, from calling on this account in a server.
    pub fn suppressed(&self, guild: &str) -> (bool, bool) {
        self.settings.get(guild).map_or((false, false), |settings| {
            (settings.suppress_everyone, settings.suppress_roles)
        })
    }

    /// Whether a server is muted in the notification settings.
    pub fn server_muted(&self, guild: &str) -> bool {
        self.server_muted_at(guild, now())
    }

    /// [`Self::server_muted`] at `now`, for a snapshot that asks for every
    /// server at once.
    pub fn server_muted_at(&self, guild: &str, now: u64) -> bool {
        self.settings
            .get(guild)
            .is_some_and(|settings| settings.mute.active(now))
    }

    /// A server's text channel's muted, unread and mention state, for an
    /// account with `access` to it, as a snapshot marks it. While Anti Ping
    /// hides the server's mentions, only those it let through count.
    pub fn channel(&self, guild: &str, channel: &Channel, access: Access) -> (bool, bool, u64) {
        self.channel_at(guild, channel, access, now())
    }

    /// [`Self::channel`] at `now`: a snapshot asks for every channel, and
    /// reads the clock once.
    pub fn channel_at(
        &self,
        guild: &str,
        channel: &Channel,
        access: Access,
        now: u64,
    ) -> (bool, bool, u64) {
        let settings = self.settings.get(guild);
        let channel_muted =
            |id: &str| settings.is_some_and(|settings| settings.channel_muted(id, now));
        // A thread's parent is its channel, and it has a mute of its own.
        let muted = channel_muted(&channel.id)
            || channel.parent.as_deref().is_some_and(channel_muted)
            || channel
                .thread
                .as_ref()
                .is_some_and(|thread| thread.mute.active(now));
        let (unread, mut mentions) = self.state(guild, &channel.id);
        if mentions > 0 && crate::notify_rules::current().hides_pings(guild) {
            mentions = self
                .pinged
                .get(&channel.id)
                .copied()
                .unwrap_or_default()
                .min(mentions);
        }
        let readable = access != Access::Hidden;
        (
            muted,
            readable && unread && !muted,
            if readable { mentions } else { 0 },
        )
    }

    /// Whether a channel or DM has something to read, muted or not, which
    /// a muted one shows nowhere: Mark As Read and reading it go by this.
    pub fn behind(&self, guild: &str, channel: &str) -> bool {
        let (unread, mentions) = self.state(guild, channel);
        unread || mentions > 0
    }

    /// Whether a DM is muted and unread, its mentions and the last message
    /// read. A muted DM shows neither unread nor mentions, as in Discord.
    pub fn private_marks(&self, id: &str) -> (bool, bool, u64, u64) {
        self.private_marks_at(id, now())
    }

    /// [`Self::private_marks`] at `now`, for a snapshot that asks for every
    /// DM at once.
    pub fn private_marks_at(&self, id: &str, now: u64) -> (bool, bool, u64, u64) {
        let muted = self
            .settings
            .get(PRIVATE)
            .is_some_and(|settings| settings.channel_muted(id, now));
        let (unread, mentions) = self.state(PRIVATE, id);
        (
            muted,
            unread && !muted,
            if muted { 0 } else { mentions },
            self.last_read(PRIVATE, id),
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ready;

    #[test]
    fn notifies_by_level_mute_and_mention() {
        let ready = json!({
            "guilds": [
                {"id": "10", "properties": {"name": "All", "default_message_notifications": 0}},
                {"id": "20", "properties": {"name": "Big", "default_message_notifications": 1}},
            ],
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "muted": false, "message_notifications": 3, "channel_overrides": [
                    {"channel_id": "12", "muted": false, "message_notifications": 2},
                    {"channel_id": "4", "muted": true, "message_notifications": 3},
                ]},
                {"guild_id": null, "channel_overrides": [{"channel_id": "50", "muted": true}]},
            ]},
        });
        let unreads = Unreads::from_ready(&ready);
        let roles = HashMap::new();
        let message = |guild: Option<&str>, channel: &str, extra: Value| {
            let mut message = json!({"id": "600", "channel_id": channel, "author": {"id": "2"}});
            if let Some(guild) = guild {
                message["guild_id"] = guild.into();
            }
            message
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            message
        };
        let notifies = |message: &Value, category: Option<&str>| {
            let place = message["channel_id"].as_str().unwrap();
            unreads.notifies(message, "1", &roles, (place, category, None), true)
        };
        let ping = json!({"mentions": [{"id": "1"}]});
        // The server's default: every message.
        assert!(notifies(&message(Some("10"), "11", json!({})), None));
        // A channel set to nothing stays quiet, even for a mention.
        assert!(!notifies(&message(Some("10"), "12", ping.clone()), None));
        // A muted category leaves mentions only.
        assert!(!notifies(&message(Some("10"), "13", json!({})), Some("4")));
        assert!(notifies(
            &message(Some("10"), "13", ping.clone()),
            Some("4")
        ));
        // A large server defaults to mentions.
        assert!(!notifies(&message(Some("20"), "21", json!({})), None));
        assert!(notifies(&message(Some("20"), "21", ping), None));
        // A thread this account isn't in notifies of mentions, but not where
        // its channel is set to nothing.
        let thread = ready::Thread::default();
        let in_thread = |channel: &str| {
            let message = message(Some("10"), "90", json!({"mentions": [{"id": "1"}]}));
            unreads.notifies(&message, "1", &roles, (channel, None, Some(&thread)), true)
        };
        assert!(in_thread("11"));
        assert!(!in_thread("12"));
        // DMs notify unless muted; own messages and joins never do.
        assert!(notifies(&message(None, "40", json!({})), None));
        assert!(!notifies(&message(None, "50", json!({})), None));
        assert!(!notifies(
            &message(None, "40", json!({"author": {"id": "1"}})),
            None
        ));
        assert!(!notifies(
            &message(Some("10"), "11", json!({"type": 7})),
            None
        ));
        // An app's answer to a slash command or a context menu command
        // notifies as a message does: here, when it mentions this account.
        for kind in [20, 23] {
            let answer = json!({"type": kind, "author": {"id": "3", "bot": true},
                "mentions": [{"id": "1"}]});
            assert!(notifies(&message(Some("20"), "21", answer), None));
            let quiet = json!({"type": kind, "author": {"id": "3", "bot": true}});
            assert!(!notifies(&message(Some("20"), "21", quiet), None));
        }
    }

    #[test]
    fn unlisted_channels_are_those_not_known_nor_a_servers() {
        let read = |id: &str, last: &str, flags: u64| json!({"id": id, "last_message_id": last, "mention_count": 0, "flags": flags});
        let unreads = Unreads::from_ready(&json!({
            "read_state": {"entries": [
                read("40", "500", 0),
                read("41", "600", 0),
                read("42", "700", 1),
                read("43", "800", 2),
                read("44", "900", 4),
            ], "partial": false, "version": 1},
        }));
        assert_eq!(unreads.unlisted(|channel| channel == "40"), ["44", "41"]);
    }

    /// A server's #general, read up to its newest message, 500, where only
    /// mentions notify.
    fn read_general() -> Unreads {
        Unreads::from_ready(&json!({
            "guilds": [{"id": "10",
                "properties": {"name": "Test", "default_message_notifications": 1},
                "channels": [{"id": "11", "type": 0, "last_message_id": "500"}]}],
            "read_state": {"entries": [
                {"id": "11", "last_message_id": "500", "mention_count": 0},
            ], "partial": false, "version": 1},
        }))
    }

    /// A poll's result comes in its maker's name, but they didn't write it:
    /// it read the channel as their own message does.
    #[test]
    fn the_result_of_its_own_poll_is_unread_and_mentions_nobody() {
        let mut unreads = read_general();
        let result = json!({"id": "600", "channel_id": "11", "guild_id": "10", "type": 46,
            "author": {"id": "1"}, "mentions": [{"id": "1"}]});
        assert!(unreads.apply(&Event::MessageCreate, &result, "1", &HashMap::new()));
        assert_eq!(unreads.state("10", "11"), (true, 0));
        assert_eq!(unreads.last_read("10", "11"), 500);
    }

    /// A DM with no read state of its own counts as read, which a new
    /// message must not carry along with it.
    #[test]
    fn the_result_of_its_own_poll_in_a_dm_never_read_is_unread() {
        let mut unreads = Unreads::default();
        unreads.last_messages.insert("40".into(), 500);
        let result = json!({"id": "600", "channel_id": "40", "type": 46, "author": {"id": "1"}});
        assert!(unreads.apply(&Event::MessageCreate, &result, "1", &HashMap::new()));
        assert_eq!(unreads.state(PRIVATE, "40"), (true, 0));
    }

    /// The echo of an ack for where the channel already was read cleared
    /// the mention that came in between.
    #[test]
    fn the_echo_of_an_ack_keeps_the_mentions_since() {
        let mut unreads = read_general();
        let roles = HashMap::new();
        let mention = json!({"id": "600", "channel_id": "11", "guild_id": "10", "type": 0,
            "author": {"id": "2"}, "mentions": [{"id": "1"}]});
        assert!(unreads.apply(&Event::MessageCreate, &mention, "1", &roles));
        let mut ack = json!({"channel_id": "11", "message_id": "500", "mention_count": 0});
        assert!(!unreads.apply(&Event::MessageAck, &ack, "1", &roles));
        assert_eq!(unreads.state("10", "11"), (true, 1));
        // Mark Unread on another device still says how many there are.
        ack["manual"] = json!(true);
        ack["mention_count"] = json!(3);
        assert!(unreads.apply(&Event::MessageAck, &ack, "1", &roles));
        assert_eq!(unreads.state("10", "11"), (true, 3));
    }

    /// A new post is its forum's newest message: someone else's makes it
    /// unread, this account's own reads it.
    #[test]
    fn a_new_post_makes_its_forum_unread_unless_its_own() {
        let mut unreads = read_general();
        let roles = HashMap::new();
        let post = |id: &str, owner: &str, kind: u64| {
            json!({"id": id, "type": kind, "guild_id": "10", "parent_id": "11",
                "owner_id": owner, "newly_created": true})
        };
        unreads.apply(&Event::ThreadCreate, &post("600", "2", 12), "1", &roles);
        assert_eq!(
            unreads.state("10", "11"),
            (false, 0),
            "a private thread isn't shown there"
        );
        unreads.apply(&Event::ThreadCreate, &post("601", "2", 11), "1", &roles);
        assert_eq!(unreads.state("10", "11"), (true, 0));
        unreads.apply(&Event::ThreadCreate, &post("602", "1", 11), "1", &roles);
        assert_eq!(unreads.state("10", "11"), (false, 0));
        assert_eq!(unreads.last_read("10", "11"), 602);
    }

    /// A server's default notification level changed while BACKCORD runs
    /// was learned only with the next READY.
    #[test]
    fn a_servers_new_default_level_decides_at_once() {
        let mut unreads = read_general();
        let roles = HashMap::new();
        let message = json!({"id": "600", "channel_id": "11", "guild_id": "10", "type": 0,
            "author": {"id": "2"}});
        let place = ("11", None, None);
        assert!(!unreads.notifies(&message, "1", &roles, place, true));
        let update = json!({"id": "10", "name": "Test", "default_message_notifications": 0});
        unreads.apply(&Event::GuildUpdate, &update, "1", &roles);
        assert!(unreads.notifies(&message, "1", &roles, place, true));
    }

    #[test]
    fn a_new_message_in_a_read_dm_keeps_where_it_was_read() {
        let ready = json!({
            "private_channels": [{"id": "40", "type": 1, "last_message_id": "500"}],
            "read_state": {"entries": [], "partial": false, "version": 1},
        });
        let mut unreads = Unreads::from_ready(&ready);
        assert_eq!(
            unreads.last_read(PRIVATE, "40"),
            500,
            "read without a read state"
        );
        let message = json!({"id": "600", "channel_id": "40", "type": 0, "author": {"id": "2"}});
        assert!(unreads.apply(&Event::MessageCreate, &message, "1", &HashMap::new()));
        assert_eq!(unreads.last_read(PRIVATE, "40"), 500);
        assert_eq!(unreads.state(PRIVATE, "40"), (true, 1));
    }

    #[test]
    fn counts_unread_messages_while_on() {
        let ready = json!({
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "type": 0, "last_message_id": "500"},
                {"id": "12", "type": 0, "last_message_id": "500"},
            ]}],
            "read_state": {"entries": [
                {"id": "11", "last_message_id": "500", "mention_count": 0},
                {"id": "12", "last_message_id": "400", "mention_count": 0},
            ], "partial": false, "version": 1},
        });
        let mut unreads = Unreads::from_ready(&ready);
        let roles = HashMap::new();
        let message = |id: &str, channel: &str, author: &str| {
            json!({"id": id, "channel_id": channel, "guild_id": "10", "type": 0,
                   "author": {"id": author}})
        };
        let send = |unreads: &mut Unreads, id: &str, channel: &str, author: &str| {
            unreads.apply(
                &Event::MessageCreate,
                &message(id, channel, author),
                "1",
                &roles,
            )
        };
        // Off, nothing is counted.
        send(&mut unreads, "600", "11", "2");
        assert_eq!(unreads.count("11"), Count::default());
        // On, each message from someone else counts; one read before is
        // exact, one unread already counts at least so many.
        set_counts(true);
        assert!(send(&mut unreads, "601", "11", "2"));
        assert!(
            send(&mut unreads, "602", "11", "2"),
            "an unread channel counts on"
        );
        assert!(send(&mut unreads, "603", "12", "2"));
        assert_eq!(
            unreads.count("11"),
            Count {
                messages: 2,
                more: true
            }
        );
        assert_eq!(
            unreads.count("12"),
            Count {
                messages: 1,
                more: true
            }
        );
        unreads.mark_read("10", "11");
        assert_eq!(unreads.count("11"), Count::default());
        send(&mut unreads, "604", "11", "2");
        assert_eq!(
            unreads.count("11"),
            Count {
                messages: 1,
                more: false
            }
        );
        // Sending, or reading elsewhere, reads it.
        send(&mut unreads, "605", "11", "1");
        assert_eq!(unreads.count("11"), Count::default());
        let ack = json!({"channel_id": "12", "message_id": "603"});
        unreads.apply(&Event::MessageAck, &ack, "1", &roles);
        assert_eq!(unreads.count("12"), Count::default());
        set_counts(false);
        send(&mut unreads, "606", "12", "2");
        assert_eq!(unreads.count("12"), Count::default());
        // A count from before the badge went off isn't exact once it's back.
        set_counts(true);
        send(&mut unreads, "607", "11", "2");
        set_counts(false);
        send(&mut unreads, "608", "11", "2");
        set_counts(true);
        assert_eq!(unreads.count("11"), Count::default());
        send(&mut unreads, "609", "11", "2");
        assert_eq!(
            unreads.count("11"),
            Count {
                messages: 1,
                more: true
            }
        );
        set_counts(false);
    }

    /// A count stayed exact though Discord told of messages it didn't send,
    /// and went on after a reconnect from messages read elsewhere meanwhile.
    #[test]
    fn a_count_follows_what_was_missed_and_read_elsewhere() {
        let mut unreads = read_general();
        let roles = HashMap::new();
        let send = |unreads: &mut Unreads, id: &str| {
            let message = json!({"id": id, "channel_id": "11", "guild_id": "10", "type": 0,
                "author": {"id": "2"}});
            unreads.apply(&Event::MessageCreate, &message, "1", &roles);
        };
        let count = |messages, more| Count { messages, more };
        set_counts(true);
        send(&mut unreads, "600");
        send(&mut unreads, "601");
        let told = |last: &str| json!({"guild_id": "10", "updated_channels": [{"id": "11", "last_message_id": last}]});
        unreads.apply(&Event::PassiveUpdateV2, &told("601"), "1", &roles);
        assert_eq!(unreads.count("11"), count(2, false), "none missed");
        unreads.apply(&Event::PassiveUpdateV2, &told("605"), "1", &roles);
        assert_eq!(unreads.count("11"), count(2, true));
        unreads.pinged.insert("11".into(), 1);
        // A new session with the channel read no further: they go on.
        let ready = |read: &str| {
            json!({"read_state": {"partial": true, "entries": [
                {"id": "11", "last_message_id": read, "mention_count": 0},
            ]}, "user_guild_settings": {"partial": true}})
        };
        let same = Unreads::from_ready_with(&ready("500"), Some(unreads.clone()));
        assert_eq!(same.count("11"), count(2, true));
        assert_eq!(same.pinged.get("11"), Some(&1));
        // Read on another device meanwhile, the next message is the first.
        let mut read = Unreads::from_ready_with(&ready("605"), Some(unreads));
        assert_eq!(read.count("11"), Count::default());
        assert!(read.pinged.is_empty());
        send(&mut read, "606");
        assert_eq!(read.count("11"), count(1, false));
        set_counts(false);
    }

    #[test]
    fn tracks_unreads_mentions_and_mutes() {
        let ready = json!({
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "4", "type": 4, "position": 0},
                {"id": "11", "type": 0, "last_message_id": "500"},
                {"id": "12", "type": 0, "last_message_id": "500"},
                {"id": "13", "type": 0, "last_message_id": "50"},
                {"id": "14", "type": 0, "last_message_id": "900", "parent_id": "4"},
            ]}],
            "read_state": {"entries": [
                {"id": "11", "last_message_id": "500", "mention_count": 0},
                {"id": "12", "last_message_id": "400", "mention_count": 0},
            ], "partial": false, "version": 1},
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "muted": false, "suppress_everyone": true,
                 "channel_overrides": [{"channel_id": "4", "muted": true, "mute_config": null}]},
            ]},
        });
        let mut unreads = Unreads::from_ready(&ready);
        unreads.learn_own_member("10", &json!({"joined_at": "2015-01-01T00:00:00+00:00"}));
        let mut server = ready::servers(&ready).remove(0);
        let state = |unreads: &Unreads, server: &mut ready::Server| {
            server
                .text_channels
                .iter()
                .map(|channel| {
                    let (_, unread, mentions) =
                        unreads.channel(&server.id, channel, ready::Access::Join);
                    (unread, mentions)
                })
                .collect::<Vec<_>>()
        };
        // 13 was never read but has messages since joining; 14 is in a muted category.
        assert_eq!(
            state(&unreads, &mut server),
            [(false, 0), (true, 0), (true, 0), (false, 0)]
        );

        let roles = HashMap::from([("10".to_owned(), vec!["30".to_owned()])]);
        let message = |id: &str, extra: Value| {
            let mut message =
                json!({"id": id, "channel_id": "11", "guild_id": "10", "author": {"id": "2"}});
            message
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            message
        };
        assert!(unreads.apply(
            &Event::MessageCreate,
            &message("600", json!({})),
            "1",
            &roles
        ));
        assert!(unreads.apply(
            &Event::MessageCreate,
            &message("601", json!({"mentions": [{"id": "1"}]})),
            "1",
            &roles
        ));
        unreads.apply(
            &Event::MessageCreate,
            &message("602", json!({"mention_roles": ["30"]})),
            "1",
            &roles,
        );
        unreads.apply(
            &Event::MessageCreate,
            &message("603", json!({"mention_everyone": true})),
            "1",
            &roles,
        );
        assert_eq!(
            state(&unreads, &mut server)[0],
            (true, 2),
            "@everyone is suppressed"
        );
        assert!(
            !unreads.apply(
                &Event::MessageCreate,
                &message("604", json!({})),
                "1",
                &roles
            ),
            "already unread"
        );

        // Where each channel was read up to, for the "New" divider: never
        // read counts from joining.
        let read = |unreads: &Unreads, server: &ready::Server| {
            server
                .text_channels
                .iter()
                .map(|channel| unreads.last_read(&server.id, &channel.id))
                .collect::<Vec<_>>()
        };
        let joined = snowflake_at(iso_ms("2015-01-01T00:00:00+00:00").unwrap());
        assert_eq!(read(&unreads, &server), [500, 400, joined, joined]);

        assert_eq!(unreads.mark_read("10", "11").as_deref(), Some("604"));
        assert_eq!(unreads.mark_read("10", "11"), None);
        assert_eq!(state(&unreads, &mut server)[0], (false, 0));
        assert_eq!(read(&unreads, &server)[0], 604);
        // Mark Unread sets the read message before the one it's on.
        unreads.mark_unread("11", 601, 1);
        assert_eq!(state(&unreads, &mut server)[0], (true, 1));
        assert_eq!(read(&unreads, &server)[0], 601);
        unreads.mark_read("10", "11");
        // An older ack that comes late changes nothing, unless it's Mark
        // Unread elsewhere.
        let mut ack = json!({"channel_id": "11", "message_id": "602"});
        assert!(!unreads.apply(&Event::MessageAck, &ack, "1", &roles));
        assert_eq!(read(&unreads, &server)[0], 604);
        ack["manual"] = json!(true);
        assert!(unreads.apply(&Event::MessageAck, &ack, "1", &roles));
        assert_eq!(read(&unreads, &server)[0], 602);
        unreads.mark_read("10", "11");

        unreads.apply(
            &Event::MessageAck,
            &json!({"channel_id": "12", "message_id": "500"}),
            "1",
            &roles,
        );
        unreads.apply(
            &Event::MessageCreate,
            &json!({"id": "700", "channel_id": "13", "guild_id": "10", "author": {"id": "1"}}),
            "1",
            &roles,
        );
        assert_eq!(state(&unreads, &mut server)[1..3], [(false, 0), (false, 0)]);
    }

    #[test]
    fn a_thread_started_from_an_old_message_leaves_its_channel_read() {
        let mut unreads = Unreads::from_ready(&json!({
            "guilds": [{"id": "10", "channels": [{"id": "11", "type": 0, "last_message_id": "500"}]}],
            "read_state": {"entries": [{"id": "11", "last_message_id": "500"}], "partial": false},
        }));
        let thread = json!({"id": "400", "parent_id": "11", "guild_id": "10", "type": 11,
            "owner_id": "1", "newly_created": true});
        unreads.apply(&Event::ThreadCreate, &thread, "1", &HashMap::new());
        assert_eq!(unreads.state("10", "11"), (false, 0));
    }

    /// What someone silenced wrote stays quiet once another device read
    /// part of it; marked unread there, it's unread.
    #[test]
    fn a_silenced_dm_stays_quiet_as_another_device_reads_it() {
        let mut unreads = Unreads::default();
        unreads.last_messages.insert("40".into(), 600);
        unreads.reads.insert(
            "40".into(),
            Read {
                last: 500,
                mentions: 0,
            },
        );
        unreads.quiet.insert("40".into(), (500, 600));
        let mut ack = json!({"channel_id": "40", "message_id": "550"});
        assert!(unreads.apply(&Event::MessageAck, &ack, "1", &HashMap::new()));
        assert_eq!(unreads.last_read(PRIVATE, "40"), 550);
        assert_eq!(unreads.state(PRIVATE, "40"), (false, 0));
        ack["manual"] = json!(true);
        assert!(unreads.apply(&Event::MessageAck, &ack, "1", &HashMap::new()));
        assert_eq!(unreads.state(PRIVATE, "40"), (true, 0));
    }

    #[test]
    fn a_silenced_dm_shows_no_mention_after_a_new_ready() {
        let mut kept = Unreads::default();
        kept.last_messages.insert("40".into(), 600);
        kept.quiet.insert("40".into(), (500, 600));
        let unreads = Unreads::from_ready_with(
            &json!({
                "read_state": {"entries": [{"id": "40", "last_message_id": "500", "mention_count": 1}],
                    "partial": true},
            }),
            Some(kept),
        );
        assert_eq!(unreads.state(PRIVATE, "40"), (false, 0));
    }
}
