//! The member lists BACKCORD shows beside a channel: the one on screen, those
//! kept for channels shown lately, and the subscriptions that bring them.

use std::{
    cell::OnceCell,
    collections::HashMap,
    pin::Pin,
    sync::{Arc, RwLock},
};

use anyhow::Result;
use serde_json::Value;
use tokio::{
    sync::{broadcast, watch},
    time::{Duration, Instant, Sleep},
};

use super::{Listed, Live, Snapshot, tracker::Tracker};
use crate::{
    cache,
    event::Event,
    gateway::{Dispatch, Gateway},
    member_list::{ListedMember, MemberList, Presence, Told},
    message::Names,
    ready::PRIVATE,
};

/// How soon a server's voice channels' statuses may be asked for again.
const REASK: Duration = Duration::from_secs(120);
/// The servers with a call going asked for their statuses as a session
/// starts, at most.
const BUSY_ASKED: usize = 40;
/// Member lists kept for channels shown again.
const LISTS: usize = 40;
/// How long a member list Discord sent stands without asking again. A list
/// Discord still sends stays current however old.
const LIST_FRESH: Duration = Duration::from_secs(10 * 60);
/// The servers subscribed to again after reconnecting, at most: the latest
/// opened or pointed at. Hours of pointing at servers on the rail added up
/// to 50 and more, each sent on its own as the session came back, and
/// Discord closed the new session (4000) within a second, again and again.
const MOST_VIEWED: usize = 20;
/// Servers in one GUILD_SUBSCRIPTIONS_BULK when subscribing again, as the
/// web client sends them: well within the gateway's 4096 bytes a command.
const SUBSCRIBED_AT_ONCE: usize = 10;

pub(super) struct MemberLists {
    live: broadcast::Sender<Live>,
    names: Arc<RwLock<Names>>,
    /// Servers with a channel on screen or pointed at, the latest last;
    /// the last [`MOST_VIEWED`] are subscribed again after reconnecting,
    /// and all in `windows` and the one on screen.
    viewing: Vec<String>,
    /// The servers with a chat window open (`chatwin.rs` in backcord-iced),
    /// which stay in `viewing` whatever is opened since: this session
    /// deletes the timed messages sent there, so it must hear them.
    windows: Vec<String>,
    /// The servers asked this session when their busy voice channels'
    /// calls started and their statuses, with op 43, and when; the server on
    /// screen, a forum's included, which a new session asks again; none for
    /// a DM.
    asked: HashMap<String, Instant>,
    on_screen: Option<String>,
    /// The server and channel whose member list is on screen.
    listing: Option<(String, String)>,
    /// The group DM on screen, whose members BACKCORD lists itself.
    group: Option<String>,
    /// Member lists of channels shown lately, newest last, to show again at
    /// once while Discord sends them afresh. Shared with those the cache
    /// saves: one changes through [`Arc::make_mut`], and only when it does,
    /// or every list would be there twice.
    kept: Vec<Arc<MemberList>>,
    /// The member list of the channel on screen, while connected.
    shown: Option<MemberList>,
    /// The readers each server's subscription lists, while connected.
    subscribed: HashMap<String, String>,
    /// When the list on screen goes stale, unless Discord still sends it.
    stale: Pin<Box<Sleep>>,
    /// This account's presence as it last told Discord, which its row
    /// shows: Discord lists it online even while it's invisible.
    own: Presence,
}

impl MemberLists {
    pub(super) fn new(
        kept: Vec<Arc<MemberList>>,
        live: broadcast::Sender<Live>,
        names: Arc<RwLock<Names>>,
        own: Presence,
    ) -> Self {
        Self {
            live,
            names,
            viewing: Vec::new(),
            windows: Vec::new(),
            asked: HashMap::new(),
            on_screen: None,
            listing: None,
            group: None,
            kept,
            shown: None,
            subscribed: HashMap::new(),
            stale: Box::pin(tokio::time::sleep(LIST_FRESH)),
            own,
        }
    }

    /// Shows this account's row with the presence it just told Discord.
    pub(super) fn own_presence(&mut self, tracker: &Tracker, presence: Presence) {
        if self.own != presence {
            self.own = presence;
            self.publish(tracker);
            self.publish_group(tracker);
        }
    }

    /// The channel whose member list is on screen, and how many people can
    /// read it and are online, as [`Snapshot::listed`].
    pub(super) fn listed(&self) -> Option<Listed> {
        self.shown.as_ref().and_then(listed)
    }

    /// Bot Accounts: the server, channel and readers of the list on screen.
    pub(super) fn showing(&self) -> Option<(String, String, String)> {
        self.shown.as_ref().map(|list| {
            (
                list.guild().to_owned(),
                list.channel().to_owned(),
                list.readers().to_owned(),
            )
        })
    }

    /// Picks up the list on screen in a new session, which has no
    /// subscriptions: those of servers on screen go again. The server whose
    /// channel is on screen is asked again when its voice channels' calls
    /// started; the others are as they're opened.
    pub(super) async fn connect(&mut self, tracker: &Tracker, gateway: &mut Gateway) -> Result<()> {
        self.shown = self.listing.clone().map(|(guild, channel)| {
            let readers = tracker.readers(&guild, &channel);
            self.take(&guild, &channel, &readers)
        });
        self.subscribe_viewed(gateway).await?;
        if let Some(guild) = self.on_screen.clone() {
            self.ask(gateway, &guild).await?;
        }
        self.stale.as_mut().reset(Instant::now() + LIST_FRESH);
        Ok(())
    }

    /// A lost connection resumed the session: its subscriptions go again,
    /// as a new session's do, so the servers on screen or pointed at, and
    /// the member list on screen, keep coming live rather than stop where
    /// the connection dropped. Discord answers the list's with a sync, which
    /// also brings what changed while it was lost.
    pub(super) async fn resumed(&mut self, gateway: &mut Gateway) -> Result<()> {
        self.subscribe_viewed(gateway).await?;
        self.stale.as_mut().reset(Instant::now() + LIST_FRESH);
        Ok(())
    }

    /// Subscribes to the servers on screen or pointed at lately, the one
    /// whose list is on screen with that list's channel: [`SUBSCRIBED_AT_ONCE`]
    /// a command, not one each.
    async fn subscribe_viewed(&mut self, gateway: &mut Gateway) -> Result<()> {
        self.subscribed.clear();
        let mut all = Vec::with_capacity(self.viewing.len());
        for guild in &self.viewing {
            let mut channel = None;
            if let Some(list) = self.shown.as_ref().filter(|list| list.guild() == guild) {
                self.subscribed
                    .insert(guild.clone(), list.readers().to_owned());
                channel = Some(list.channel().to_owned());
            }
            all.push((guild.clone(), channel));
        }
        for some in all.chunks(SUBSCRIBED_AT_ONCE) {
            gateway.subscribe_all(some).await?;
        }
        // The list on screen goes on from where it was scrolled to.
        if let Some(list) = self.shown.as_ref().filter(|list| list.window() > 0) {
            gateway
                .subscribe_window(list.guild(), Some(list.channel()), list.window())
                .await?;
        }
        Ok(())
    }

    /// Notes `guild` opened or pointed at, the latest; whether it's new.
    /// Only the last [`MOST_VIEWED`] are kept, beside the chat windows' and
    /// the one on screen.
    fn note_viewed(&mut self, guild: &str) -> bool {
        let new = match self.viewing.iter().position(|kept| kept == guild) {
            Some(at) => {
                let kept = self.viewing.remove(at);
                self.viewing.push(kept);
                false
            }
            None => {
                self.viewing.push(guild.to_owned());
                true
            }
        };
        self.forget_oldest();
        new
    }

    /// Leaves the last [`MOST_VIEWED`] servers viewed, every one with a chat
    /// window open, and the one on screen: pointing at 20 others on the rail
    /// left it out, and it went silent once the connection came back.
    fn forget_oldest(&mut self) {
        let (windows, on_screen) = (&self.windows, &self.on_screen);
        let stays = |guild: &String| windows.contains(guild) || on_screen.as_ref() == Some(guild);
        let others = self.viewing.iter().filter(|guild| !stays(guild));
        let mut over = others.count().saturating_sub(MOST_VIEWED);
        if over > 0 {
            self.viewing.retain(|guild| {
                let goes = over > 0 && !stays(guild);
                over -= usize::from(goes);
                !goes
            });
        }
    }

    /// Notes the servers with a chat window open now, in place of those
    /// before; the ones not subscribed to yet. Asked while Discord can't be
    /// told, the next session subscribes to them.
    pub(super) fn note_windows(&mut self, guilds: Vec<String>) -> Vec<String> {
        let new: Vec<String> = guilds
            .iter()
            .filter(|guild| !self.viewing.contains(guild))
            .cloned()
            .collect();
        self.viewing.extend(new.iter().cloned());
        self.windows = guilds;
        self.forget_oldest();
        new
    }

    /// The servers with a chat window open changed: subscribed to as one
    /// opened is, or a large one's messages wouldn't come.
    pub(super) async fn hear(&mut self, gateway: &mut Gateway, guilds: Vec<String>) -> Result<()> {
        let new: Vec<_> = self
            .note_windows(guilds)
            .into_iter()
            .map(|guild| (guild, None))
            .collect();
        for some in new.chunks(SUBSCRIBED_AT_ONCE) {
            gateway.subscribe_all(some).await?;
        }
        Ok(())
    }

    /// Drops what only a session had. The list on screen is kept with the
    /// others, so the next session, or the saved account while offline,
    /// shows it again at once.
    pub(super) fn disconnected(&mut self) {
        if let Some(list) = self.shown.take() {
            self.keep(list);
        }
        self.subscribed.clear();
        self.asked.clear();
    }

    /// Asks when `guild`'s busy voice channels' calls started and their
    /// statuses. Discord says when one changes after that, but as Discord's
    /// client, it's asked again as the server opens, at most every
    /// [`REASK`], so one answer lost doesn't leave it without them.
    async fn ask(&mut self, gateway: &mut Gateway, guild: &str) -> Result<()> {
        let now = Instant::now();
        if self
            .asked
            .get(guild)
            .is_some_and(|at| now.duration_since(*at) < REASK)
        {
            return Ok(());
        }
        self.asked.insert(guild.to_owned(), now);
        tracing::info!(guild, "asking for voice channels' statuses");
        gateway.request_channel_info(guild).await
    }

    /// A server pointed at on the rail: subscribed to as one opened is, so
    /// its calls' comings and goings arrive live rather than summed up now
    /// and then (PASSIVE_UPDATE), or not at all. Once a session, and again
    /// in the next with those opened.
    pub(super) async fn peek(&mut self, gateway: &mut Gateway, guild: String) -> Result<()> {
        if !self.note_viewed(&guild) {
            return Ok(());
        }
        tracing::debug!(guild, "subscribing to a server pointed at");
        gateway.subscribe(&guild, None).await
    }

    /// Asks for the voice statuses and call times of every server with a
    /// call going, as a session starts, so each shows them as it opens; at
    /// most [`BUSY_ASKED`], which the gateway's queue sends within
    /// Discord's limit.
    pub(super) async fn ask_all_busy(
        &mut self,
        tracker: &Tracker,
        gateway: &mut Gateway,
    ) -> Result<()> {
        for guild in tracker.busy_servers().into_iter().take(BUSY_ASKED) {
            self.ask(gateway, &guild).await?;
        }
        Ok(())
    }

    /// A call started in a server not asked this session: its statuses,
    /// so they're there when it's opened.
    pub(super) async fn ask_new_call(
        &mut self,
        tracker: &Tracker,
        gateway: &mut Gateway,
        guild: &str,
    ) -> Result<()> {
        if guild != PRIVATE && !self.asked.contains_key(guild) && tracker.has_voice(guild) {
            self.ask(gateway, guild).await?;
        }
        Ok(())
    }

    /// Asks for a server's voice statuses and call times as soon as it
    /// shows a call going, so its rows have them when it is opened.
    pub(super) async fn ask_busy(
        &mut self,
        tracker: &Tracker,
        gateway: &mut Gateway,
        guild: &str,
    ) -> Result<()> {
        if tracker.has_voice(guild) {
            self.ask(gateway, guild).await?;
        }
        Ok(())
    }

    /// A server came back from an outage or was joined again. One opened or
    /// pointed at is subscribed to again, as its subscription went with it,
    /// and Discord's client does. One asked this session, or on screen, is
    /// asked again when its calls started, having lost its times.
    pub(super) async fn server_back(&mut self, gateway: &mut Gateway, guild: &str) -> Result<()> {
        if let Some((channel, window)) = self.subscribe_back(guild) {
            gateway
                .subscribe_window(guild, channel.as_deref(), window)
                .await?;
        }
        if self.asked.contains_key(guild) || self.on_screen.as_deref() == Some(guild) {
            self.asked.remove(guild);
            self.ask(gateway, guild).await?;
        }
        Ok(())
    }

    /// What to subscribe to of a server that came back: the channel whose
    /// member list is on screen, if it's this server's, and where that's
    /// scrolled to. None for a server neither opened nor pointed at.
    fn subscribe_back(&mut self, guild: &str) -> Option<(Option<String>, usize)> {
        self.subscribed.remove(guild);
        if !self.viewing.iter().any(|viewed| viewed == guild) {
            return None;
        }
        let Some(list) = self.shown.as_ref().filter(|list| list.guild() == guild) else {
            return Some((None, 0));
        };
        self.subscribed
            .insert(guild.to_owned(), list.readers().to_owned());
        Some((Some(list.channel().to_owned()), list.window()))
    }

    /// Notes a channel on screen while Discord can't be told, and shows the
    /// member list kept for it. With [`PRIVATE`] as the server, notes the
    /// group DM on screen.
    pub(super) fn view_offline(
        &mut self,
        snapshots: &watch::Sender<Arc<Snapshot>>,
        guild: String,
        channel: Option<String>,
    ) {
        if guild == PRIVATE {
            self.group = channel;
            self.on_screen = None;
            return;
        }
        self.on_screen = Some(guild.clone());
        if let Some(channel) = channel {
            self.show_kept(snapshots, &guild, &channel);
            self.listing = Some((guild.clone(), channel));
        }
        self.group = None;
        self.note_viewed(&guild);
    }

    /// Tells Discord a server's channel is on screen, and shows its member
    /// list, at once when one is kept for it. With [`PRIVATE`] as the
    /// server, shows the group DM's members. Returns whether the list on
    /// screen changed, and with it the count [`Self::listed`] gives.
    pub(super) async fn view(
        &mut self,
        tracker: &Tracker,
        gateway: &mut Gateway,
        guild: String,
        channel: Option<String>,
    ) -> Result<bool> {
        if guild == PRIVATE {
            self.group = channel;
            self.on_screen = None;
            self.publish_group(tracker);
            return Ok(false);
        }
        self.on_screen = Some(guild.clone());
        self.group = None;
        let new = self.note_viewed(&guild);
        // When its busy voice channels' calls started, which their rows show.
        self.ask(gateway, &guild).await?;
        let Some(channel) = channel else {
            if new {
                gateway.subscribe(&guild, None).await?;
            }
            return Ok(false);
        };
        self.listing = Some((guild.clone(), channel.clone()));
        let readers = tracker.readers(&guild, &channel);
        match self.shown.as_mut() {
            // Channels with the same readers share a list.
            Some(list) if list.guild() == guild && list.readers() == readers => {
                list.show_for(&channel);
            }
            _ => {
                let list = self.take(&guild, &channel, &readers);
                if let Some(previous) = self.shown.replace(list) {
                    self.keep(previous);
                }
            }
        }
        // Shown at once from the cache, until Discord's sync.
        if self.shown.as_ref().is_some_and(MemberList::synced) {
            self.publish(tracker);
        }
        let sent = self.refresh(gateway).await;
        if new && !self.subscribed.contains_key(&guild) {
            gateway.subscribe(&guild, None).await?;
        }
        sent.map(|()| true)
    }

    /// A channel or role of `guild` changed: when other people can read the
    /// channel listed since, Discord's id for its list is another, and the
    /// list on screen would take in none of its updates. Asks for the new
    /// one; returns whether it did.
    pub(super) async fn readers_changed(
        &mut self,
        tracker: &Tracker,
        gateway: &mut Gateway,
        guild: &str,
    ) -> Result<bool> {
        if self.on_screen.as_deref() != Some(guild) {
            return Ok(false);
        }
        let Some((listed, channel)) = self.listing.clone().filter(|(listed, _)| listed == guild)
        else {
            return Ok(false);
        };
        // A channel deleted since has no list to ask for.
        let known = tracker
            .servers
            .iter()
            .any(|server| server.id == guild && server.channel(&channel).is_some());
        let readers = tracker.readers(guild, &channel);
        if !known
            || self
                .shown
                .as_ref()
                .is_none_or(|list| list.readers() == readers)
        {
            return Ok(false);
        }
        self.view(tracker, gateway, listed, Some(channel)).await
    }

    /// The list of `guild` on screen is scrolled to the row `first`: asks
    /// Discord for the rows about it, once they're other than those asked
    /// for, so a big server's list goes on past its first rows.
    pub(super) async fn scrolled(
        &mut self,
        gateway: &mut Gateway,
        guild: &str,
        first: usize,
    ) -> Result<()> {
        let Some(list) = self
            .shown
            .as_mut()
            .filter(|list| list.guild() == guild && list.synced())
        else {
            return Ok(());
        };
        if !list.scroll(first) {
            return Ok(());
        }
        self.subscribed
            .insert(list.guild().to_owned(), list.readers().to_owned());
        gateway
            .subscribe_window(list.guild(), Some(list.channel()), list.window())
            .await
    }

    /// Whether the list on screen is one Discord doesn't send, so it goes
    /// stale.
    pub(super) fn unsent(&self) -> bool {
        self.shown.as_ref().is_some_and(|list| {
            self.subscribed
                .get(list.guild())
                .is_none_or(|readers| readers != list.readers())
        })
    }

    /// Waits until the list on screen went stale without Discord sending it.
    pub(super) async fn went_stale(&mut self) {
        self.stale.as_mut().await;
    }

    /// Asks Discord for the member list on screen unless Discord already
    /// sends it. A list kept from before shows at once meanwhile, but it's
    /// subscribed again every time, as Discord's client does, so its
    /// presences and activities stay live rather than frozen.
    pub(super) async fn refresh(&mut self, gateway: &mut Gateway) -> Result<()> {
        // istantaneo
        let Some(list) = self.shown.as_mut() else {
            return Ok(());
        };
        if self
            .subscribed
            .get(list.guild())
            .is_some_and(|readers| readers == list.readers())
        {
            return Ok(());
        }
        self.subscribed
            .insert(list.guild().to_owned(), list.readers().to_owned());
        gateway.subscribe(list.guild(), Some(list.channel())).await
    }

    /// Takes in a member list update, for the list on screen or one kept;
    /// returns whether the counts on screen changed.
    pub(super) fn update(&mut self, tracker: &Tracker, data: &Value) -> bool {
        let mut names = self
            .names
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let before = names.version();
        let (mut changed, mut counted) = (false, false);
        if let Some(list) = self.shown.as_mut() {
            let counts = (list.count(), list.online());
            changed = list.apply(data, &mut names);
            counted = (list.count(), list.online()) != counts;
        }
        // Or a list kept from before, which Discord still sends.
        if !changed {
            for kept in self.kept.iter_mut().filter(|kept| kept.takes(data)) {
                if Arc::make_mut(kept).apply(data, &mut names) {
                    break;
                }
            }
        }
        let learned = names.version() != before;
        drop(names);
        // A kept list isn't published, but who changed in it may show
        // elsewhere.
        if learned && !changed {
            let _ = self.live.send(Live::Names);
        }
        // A list Discord just sent is saved for the next start.
        let sent = data["ops"]
            .as_array()
            .is_some_and(|ops| ops.iter().any(|op| op["op"] == "SYNC"));
        if changed && sent {
            cache::keep_lists(
                self.kept
                    .iter()
                    .cloned()
                    .chain(self.shown.clone().map(Arc::new))
                    .collect(),
            );
        }
        if changed {
            self.publish(tracker);
        }
        counted
    }

    /// Takes in a presence for the list on screen, and for those kept,
    /// which show it when their channel is shown again; returns whether the
    /// list on screen changed, which the session shows a moment later with
    /// the presences after it ([`Self::show_presences`]).
    pub(super) fn presence(&mut self, data: &Value) -> bool {
        let (Some(guild), Some(user)) = (data["guild_id"].as_str(), data["user"]["id"].as_str())
        else {
            return false;
        };
        // Read once, by the first list that has them, and shared by all.
        let told = OnceCell::new();
        let told = || told.get_or_init(|| Told::read(user, data));
        for kept in &mut self.kept {
            if kept.guild() == guild && kept.lists(user) {
                Arc::make_mut(kept).presence(guild, user, told);
            }
        }
        self.shown
            .as_mut()
            .is_some_and(|list| list.presence(guild, user, told))
    }

    /// Shows the list on screen with the presences it took in.
    pub(super) fn show_presences(&self, tracker: &Tracker) {
        self.publish(tracker);
    }

    /// Someone left a server, as GUILD_MEMBER_REMOVE says: every list of it,
    /// on screen or kept, leaves them out at once, as Discord's client does,
    /// rather than wait for an operation on their row, which a list Discord
    /// no longer sends never gets. Returns whether the counts on screen
    /// changed.
    pub(super) fn member_left(&mut self, tracker: &Tracker, guild: &str, user: &str) -> bool {
        for kept in &mut self.kept {
            if kept.guild() == guild && kept.lists(user) {
                Arc::make_mut(kept).left(guild, user);
            }
        }
        let Some(list) = self.shown.as_mut() else {
            return false;
        };
        let counts = (list.count(), list.online());
        if !list.left(guild, user) {
            return false;
        }
        let counted = (list.count(), list.online()) != counts;
        self.publish(tracker);
        counted
    }

    /// Someone joined a server, maybe again: the rows Discord sends for
    /// them show, though they left before.
    pub(super) fn member_joined(&mut self, guild: &str, user: &str) {
        if let Some(list) = self.shown.as_mut() {
            list.joined(guild, user);
        }
        for kept in &mut self.kept {
            if kept.lost(guild, user) {
                Arc::make_mut(kept).joined(guild, user);
            }
        }
    }

    /// Shows the list on screen again after a change to someone it lists
    /// that came without a list operation, as GUILD_MEMBER_UPDATE's roles,
    /// nickname or timeout may.
    pub(super) fn member_changed(&self, tracker: &Tracker, data: &Value) {
        let user = data["user"]["id"].as_str();
        let listed = self.shown.as_ref().is_some_and(|list| {
            data["guild_id"] == list.guild() && user.is_some_and(|user| list.lists(user))
        });
        if listed {
            self.publish(tracker);
        }
    }

    /// Shows the list on screen again after USER_UPDATE changed this
    /// account's display name or avatar, if it lists it.
    pub(super) fn user_changed(&self, tracker: &Tracker, data: &Value) {
        let user = data["id"].as_str();
        if self
            .shown
            .as_ref()
            .is_some_and(|list| user.is_some_and(|user| list.lists(user)))
        {
            self.publish(tracker);
        }
    }

    /// Shows the group DM's members again after an event that may change
    /// them. A server's events don't, but for the presences of the group's
    /// people: Discord tells of those who aren't friends only there.
    pub(super) fn group_event(&self, tracker: &Tracker, event: &Dispatch) {
        let Some(group) = self.group.as_deref() else {
            return;
        };
        let data = &event.data;
        let of_group = |user: &Value| {
            user["id"]
                .as_str()
                .is_some_and(|user| tracker.in_group(group, user))
        };
        let changes = match event.event {
            Event::PresenceUpdate => data["guild_id"].is_null() || of_group(&data["user"]),
            Event::GuildMemberListUpdate => {
                data["ops"].as_array().into_iter().flatten().any(|op| {
                    let items = op["items"].as_array().map_or(&[][..], Vec::as_slice);
                    items
                        .iter()
                        .chain([&op["item"]])
                        .map(|item| &item["member"])
                        .any(|member| member["presence"].is_object() && of_group(&member["user"]))
                })
            }
            Event::ReadySupplemental
            | Event::UserUpdate
            | Event::ChannelUpdate
            | Event::ChannelRecipientAdd
            | Event::ChannelRecipientRemove => data["guild_id"].is_null(),
            _ => false,
        };
        if changes {
            self.publish_group(tracker);
        }
    }

    /// The members of the group DM on screen.
    pub(super) fn publish_group(&self, tracker: &Tracker) {
        let Some(channel) = &self.group else {
            return;
        };
        if let Some(mut members) = tracker.group_members(channel) {
            self.show_own(&mut members, &tracker.me);
            let _ = self.live.send(Live::Members {
                channel: channel.clone(),
                readers: None,
                members: members.into(),
            });
        }
    }

    fn publish(&self, tracker: &Tracker) {
        let Some(list) = &self.shown else {
            return;
        };
        let server = tracker
            .servers
            .iter()
            .find(|server| server.id == list.guild())
            .map(Arc::as_ref);
        let names = self
            .names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut members = list.members(server, &names);
        self.show_own(&mut members, &tracker.me);
        let _ = self.live.send(Live::Members {
            channel: list.channel().to_owned(),
            readers: Some((list.guild().to_owned(), list.readers().to_owned())),
            members: members.into(),
        });
    }

    /// Gives this account's row its own presence, as Discord's apps do.
    fn show_own(&self, members: &mut [ListedMember], me: &str) {
        if let Some(member) = members.iter_mut().find(|member| member.user_id == me) {
            member.presence = self.own;
        }
    }

    /// Shows the member list kept for a channel while Discord can't send it,
    /// as when starting from the saved account.
    fn show_kept(&self, snapshots: &watch::Sender<Arc<Snapshot>>, guild: &str, channel: &str) {
        let snapshot = snapshots.borrow().clone();
        let Some(server) = snapshot.servers.iter().find(|server| server.id == guild) else {
            return;
        };
        let readers = server.readers(channel);
        let Some(list) = self
            .kept
            .iter()
            .find(|list| list.guild() == guild && list.readers() == readers && list.synced())
        else {
            return;
        };
        let mut members = {
            let names = self
                .names
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            list.members(Some(server), &names)
        };
        if let Some(me) = &snapshot.user_id {
            self.show_own(&mut members, me);
        }
        let _ = self.live.send(Live::Members {
            channel: channel.to_owned(),
            readers: Some((guild.to_owned(), readers)),
            members: members.into(),
        });
        if let Some(mut shown) = listed(list) {
            channel.clone_into(&mut shown.channel);
            snapshots.send_modify(|snapshot| {
                Arc::make_mut(snapshot).listed = Some(shown);
            });
        }
    }

    /// Keeps a member list Discord sent, for when a channel with the same
    /// readers is shown again.
    fn keep(&mut self, mut list: MemberList) {
        if !list.synced() {
            return;
        }
        // Shown again it starts from the top: only its first rows stay.
        if list.scroll(0) {
            // Discord sends other rows than its first: asked for again.
            self.subscribed.remove(list.guild());
        }
        self.kept
            .retain(|kept| kept.guild() != list.guild() || kept.readers() != list.readers());
        self.kept.push(Arc::new(list));
        if self.kept.len() > LISTS {
            self.kept.remove(0);
        }
        cache::keep_lists(self.kept.clone());
    }

    /// The member list kept for channels with these readers, shown for
    /// `channel`, or an empty one.
    fn take(&mut self, guild: &str, channel: &str, readers: &str) -> MemberList {
        match self
            .kept
            .iter()
            .position(|list| list.guild() == guild && list.readers() == readers)
        {
            Some(index) => {
                let mut list = Arc::unwrap_or_clone(self.kept.remove(index));
                list.show_for(channel);
                list
            }
            None => MemberList::new(guild.to_owned(), channel.to_owned(), readers.to_owned()),
        }
    }
}

/// A member list's channel and counts, once Discord has counted its readers.
fn listed(list: &MemberList) -> Option<Listed> {
    Some(Listed {
        channel: list.channel().to_owned(),
        count: list.count()?,
        online: list.online(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Discord's sync of list `id` in server 10, listing Bob.
    fn sync(id: &str) -> Value {
        json!({
            "guild_id": "10", "id": id, "member_count": 1,
            "groups": [{"id": "online", "count": 1}],
            "ops": [{"op": "SYNC", "range": [0, 99], "items": [
                {"group": {"id": "online", "count": 1}},
                {"member": {"user": {"id": "2", "username": "bob"}, "roles": [], "nick": null}},
            ]}],
        })
    }

    /// Only the servers opened or pointed at latest are subscribed to again
    /// after reconnecting: one opened again is the latest.
    #[tokio::test]
    async fn the_servers_subscribed_again_are_the_latest() {
        let (live, _) = broadcast::channel(8);
        let mut lists = MemberLists::new(Vec::new(), live, Arc::default(), Presence::Online);
        for guild in 0..60 {
            assert!(lists.note_viewed(&guild.to_string()));
        }
        assert_eq!(lists.viewing.len(), MOST_VIEWED);
        assert_eq!(lists.viewing.first().map(String::as_str), Some("40"));
        assert!(!lists.note_viewed("45"), "kept already");
        assert_eq!(lists.viewing.last().map(String::as_str), Some("45"));
        assert!(lists.note_viewed("3"), "forgotten, so new again");
        assert_eq!(lists.viewing.len(), MOST_VIEWED);
        assert_eq!(lists.viewing.first().map(String::as_str), Some("41"));
    }

    /// A chat window's server left the servers subscribed again once 20
    /// others were viewed: a timed message sent there was never deleted.
    #[tokio::test]
    async fn a_chat_windows_server_stays_subscribed_while_its_open() {
        let (live, _) = broadcast::channel(8);
        let mut lists = MemberLists::new(Vec::new(), live, Arc::default(), Presence::Online);
        lists.note_viewed("1");
        let windows = || vec!["1".to_owned(), "2".to_owned()];
        assert_eq!(lists.note_windows(windows()), ["2"], "1 is already");
        assert!(lists.note_windows(windows()).is_empty(), "nothing new");
        for guild in 100..160 {
            lists.note_viewed(&guild.to_string());
        }
        assert_eq!(lists.viewing.len(), MOST_VIEWED + 2);
        assert_eq!(lists.viewing[..3], ["1", "2", "140"]);
        // Closed, they're as any other.
        assert!(lists.note_windows(Vec::new()).is_empty());
        assert_eq!(lists.viewing.len(), MOST_VIEWED);
        assert_eq!(lists.viewing.first().map(String::as_str), Some("140"));
    }

    /// Pointing at 20 other servers on the rail left the one on screen out of
    /// those subscribed again: after a lost connection, a large server's
    /// messages and member list stopped with it still open.
    #[tokio::test]
    async fn the_server_on_screen_stays_subscribed_whatever_is_pointed_at() {
        let (live, _) = broadcast::channel(8);
        let mut lists = MemberLists::new(Vec::new(), live, Arc::default(), Presence::Online);
        lists.on_screen = Some("1".into());
        lists.note_viewed("1");
        for guild in 100..160 {
            lists.note_viewed(&guild.to_string());
        }
        assert_eq!(lists.viewing.len(), MOST_VIEWED + 1);
        assert_eq!(lists.viewing[..2], ["1", "140"]);
        // Another on screen, it's as any other.
        lists.on_screen = Some("159".into());
        lists.note_viewed("159");
        assert_eq!(lists.viewing.len(), MOST_VIEWED + 1);
        lists.note_viewed("200");
        assert!(!lists.viewing.contains(&"1".to_owned()));
    }

    /// A server left and joined again, or back from an outage, was taken as
    /// subscribed to still, and nothing asked Discord for it again.
    #[tokio::test]
    async fn a_server_that_came_back_is_subscribed_to_again() {
        let (live, _) = broadcast::channel(8);
        let mut lists = MemberLists::new(Vec::new(), live, Arc::default(), Presence::Online);
        assert_eq!(lists.subscribe_back("10"), None, "never opened");
        lists.note_viewed("10");
        lists.note_viewed("20");
        lists.subscribed.insert("10".into(), "everyone".into());
        // Another server's list is on screen: the server alone, and its own
        // list is asked for as it's opened.
        lists.shown = Some(MemberList::new("20".into(), "21".into(), "everyone".into()));
        assert_eq!(lists.subscribe_back("10"), Some((None, 0)));
        assert!(!lists.subscribed.contains_key("10"));
        // Its list on screen, with it.
        assert!(lists.unsent());
        assert_eq!(lists.subscribe_back("20"), Some((Some("21".into()), 0)));
        assert!(!lists.unsent());
    }

    #[tokio::test]
    async fn the_list_on_screen_is_kept_through_a_disconnect() {
        let (live, _) = broadcast::channel(8);
        let mut lists = MemberLists::new(Vec::new(), live, Arc::default(), Presence::Online);
        let mut list = MemberList::new("10".into(), "11".into(), "everyone".into());
        list.apply(&sync("everyone"), &mut Names::default());
        assert!(list.synced());
        lists.listing = Some(("10".into(), "11".into()));
        lists.shown = Some(list);
        lists.disconnected();
        assert!(lists.shown.is_none());
        // The next session takes it up again rather than starting empty.
        let taken = lists.take("10", "11", "everyone");
        assert!(taken.synced());
        assert_eq!(taken.count(), Some(1));
    }

    #[tokio::test]
    async fn the_counts_on_screen_follow_discords() {
        let (live, _) = broadcast::channel(8);
        let names = Arc::<RwLock<Names>>::default();
        let tracker = Tracker::from_ready("1".into(), &json!({}), names.clone());
        let mut lists = MemberLists::new(Vec::new(), live, names, Presence::Online);
        lists.shown = Some(MemberList::new("10".into(), "11".into(), "everyone".into()));
        assert_eq!(lists.listed(), None, "not counted before the sync");
        let mut sync = sync("everyone");
        sync["online_count"] = json!(1);
        assert!(lists.update(&tracker, &sync));
        let counted = Listed {
            channel: "11".into(),
            count: 1,
            online: Some(1),
        };
        assert_eq!(lists.listed(), Some(counted));
        // Bob goes offline: the online count changes, the members' doesn't.
        let gone = json!({"guild_id": "10", "id": "everyone", "online_count": 0, "ops": []});
        assert!(lists.update(&tracker, &gone), "the online count changed");
        assert_eq!(lists.listed().and_then(|listed| listed.online), Some(0));
        assert!(!lists.update(&tracker, &gone), "nothing new to count");
    }

    #[tokio::test]
    async fn a_channel_shown_before_keeps_its_list() {
        let (live, _) = broadcast::channel(8);
        let names = Arc::<RwLock<Names>>::default();
        let tracker = Tracker::from_ready("1".into(), &json!({}), names.clone());
        let mut lists = MemberLists::new(Vec::new(), live, names, Presence::Online);
        lists.shown = Some(MemberList::new("10".into(), "11".into(), "everyone".into()));
        lists.update(&tracker, &sync("everyone"));
        // Another channel, with other readers, is shown: Discord stops sending
        // the first list, and its sync comes once more, late.
        let second = MemberList::new("10".into(), "12".into(), "3007946959".into());
        let first = lists.shown.replace(second).unwrap();
        lists.keep(first);
        lists.update(
            &tracker,
            &json!({"guild_id": "10", "id": "everyone", "ops": [{"op": "INVALIDATE", "range": [0, 99]}]}),
        );
        lists.update(&tracker, &sync("everyone"));
        assert!(
            !lists.shown.as_ref().unwrap().synced(),
            "the first channel's list isn't the second's"
        );
        // Shown again, the first channel lists Bob still.
        let names = lists.names.clone();
        let taken = lists.take("10", "11", "everyone");
        let members = taken.members(None, &names.read().unwrap());
        assert_eq!(members.len(), 1);
    }

    /// The lists the cache saves are the service's own, not a second copy of
    /// each: only one that changes is copied, and what's saved stays.
    #[tokio::test]
    async fn a_kept_list_is_copied_only_when_it_changes() {
        let (live, _) = broadcast::channel(8);
        let mut lists = MemberLists::new(Vec::new(), live, Arc::default(), Presence::Online);
        for readers in ["everyone", "3007946959"] {
            let mut list = MemberList::new("10".into(), "11".into(), readers.into());
            list.apply(&sync(readers), &mut Names::default());
            lists.keep(list);
        }
        let saved = lists.kept.clone();
        let shared = |lists: &MemberLists| {
            let both = lists.kept.iter().zip(&saved);
            both.map(|(kept, saved)| Arc::ptr_eq(kept, saved))
                .collect::<Vec<_>>()
        };
        // Someone neither lists, someone in another server, and one joining.
        let presence = |guild: &str, user: &str| json!({"guild_id": guild, "user": {"id": user}, "status": "idle", "activities": []});
        lists.presence(&presence("10", "3"));
        lists.presence(&presence("20", "2"));
        lists.member_joined("10", "2");
        assert_eq!(shared(&lists), [true, true]);
        // Discord counts one of them again.
        let tracker = Tracker::from_ready("1".into(), &json!({}), lists.names.clone());
        let counted = json!({"guild_id": "10", "id": "everyone", "member_count": 7, "ops": []});
        lists.update(&tracker, &counted);
        assert_eq!(shared(&lists), [false, true]);
        assert_eq!(lists.kept[0].count(), Some(7));
        assert_eq!(saved[0].count(), Some(1), "what's being saved stays");
        // Bob, in both, goes idle.
        lists.presence(&presence("10", "2"));
        assert_eq!(shared(&lists), [false, false]);
    }

    /// A presence is read once for the list on screen and those kept, which
    /// share what it says; one that changes nothing changes no list.
    #[tokio::test]
    async fn a_presence_is_read_once_for_every_list() {
        let (live, _) = broadcast::channel(8);
        let mut lists = MemberLists::new(Vec::new(), live, Arc::default(), Presence::Online);
        for readers in ["everyone", "3007946959"] {
            let mut list = MemberList::new("10".into(), "11".into(), readers.into());
            list.apply(&sync(readers), &mut Names::default());
            lists.keep(list);
        }
        let mut shown = MemberList::new("10".into(), "12".into(), "5".into());
        shown.apply(&sync("5"), &mut Names::default());
        lists.shown = Some(shown);
        let playing = json!({
            "guild_id": "10", "user": {"id": "2"}, "status": "idle",
            "activities": [{"type": 0, "name": "Factorio"}],
        });
        assert!(lists.presence(&playing));
        assert!(!lists.presence(&playing), "the same again");
        let names = Names::default();
        let all = lists.kept.iter().map(|kept| &**kept).chain(&lists.shown);
        let bobs: Vec<ListedMember> = all
            .map(|list| list.members(None, &names).remove(0))
            .collect();
        assert_eq!(bobs.len(), 3);
        for bob in &bobs {
            assert_eq!(bob.presence, Presence::Idle);
            assert_eq!(bob.activity.as_deref(), Some("Playing Factorio"));
            assert!(Arc::ptr_eq(&bob.activities, &bobs[2].activities));
        }
        // Of another server, or with no server, it's no list's.
        let mut elsewhere = playing.clone();
        elsewhere["guild_id"] = json!("20");
        elsewhere["status"] = json!("dnd");
        assert!(!lists.presence(&elsewhere));
        elsewhere["guild_id"] = Value::Null;
        assert!(!lists.presence(&elsewhere));
    }

    #[tokio::test]
    async fn someone_who_left_leaves_every_list_of_the_server() {
        let (live, mut shown) = broadcast::channel(8);
        let names = Arc::<RwLock<Names>>::default();
        let tracker = Tracker::from_ready("1".into(), &json!({}), names.clone());
        let mut lists = MemberLists::new(Vec::new(), live, names.clone(), Presence::Online);
        // A list kept from another channel, and the one on screen.
        let mut kept = MemberList::new("10".into(), "12".into(), "3007946959".into());
        kept.apply(&sync("3007946959"), &mut names.write().unwrap());
        lists.kept.push(Arc::new(kept));
        lists.shown = Some(MemberList::new("10".into(), "11".into(), "everyone".into()));
        lists.update(&tracker, &sync("everyone"));
        while shown.try_recv().is_ok() {}
        // GUILD_MEMBER_REMOVE for Bob, with no operation on the list's rows.
        assert!(lists.member_left(&tracker, "10", "2"), "one fewer counted");
        match shown.try_recv() {
            Ok(Live::Members { members, .. }) => assert!(members.is_empty()),
            _ => panic!("the list on screen wasn't shown again"),
        }
        assert_eq!(lists.listed().map(|listed| listed.count), Some(0));
        let kept = lists.take("10", "12", "3007946959");
        assert!(kept.members(None, &names.read().unwrap()).is_empty());
        assert!(!lists.member_left(&tracker, "10", "2"), "gone already");
    }

    /// Someone in the group who isn't a friend is told of only by a server
    /// shared with them: their row kept the presence it opened with.
    #[tokio::test]
    async fn a_group_follows_the_presences_a_shared_server_tells_of() {
        let (live, mut shown) = broadcast::channel(8);
        let names = Arc::<RwLock<Names>>::default();
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "970041", "username": "bob"}],
            "private_channels": [{"id": "20", "type": 3, "recipient_ids": ["970041"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, names.clone());
        let mut lists = MemberLists::new(Vec::new(), live, names, Presence::Online);
        lists.group = Some("20".into());
        let mut after = |event: Event, data: Value| {
            tracker.apply(&event, &data);
            lists.group_event(&tracker, &Dispatch { event, data });
            match shown.try_recv() {
                Ok(Live::Members { members, .. }) => members
                    .iter()
                    .find(|member| member.user_id == "970041")
                    .map(|member| member.presence),
                _ => None,
            }
        };
        let presence = |user: &str, status: &str| json!({"guild_id": "10", "user": {"id": user}, "status": status, "activities": []});
        assert_eq!(
            after(Event::PresenceUpdate, presence("970041", "idle")),
            Some(Presence::Idle)
        );
        // In a row of the server's member list too.
        let row = json!({"guild_id": "10", "id": "everyone", "ops": [
            {"op": "UPDATE", "index": 1, "item": {"member": {
                "user": {"id": "970041"}, "roles": [],
                "presence": {"status": "online", "activities": []},
            }}},
        ]});
        assert_eq!(
            after(Event::GuildMemberListUpdate, row),
            Some(Presence::Online)
        );
        // Anyone else's presence there draws nothing again.
        assert_eq!(
            after(Event::PresenceUpdate, presence("970042", "idle")),
            None
        );
    }

    /// The window keeps one list for the channels with the same readers: it's
    /// told who reads a server's, and that a group's is its own.
    #[tokio::test]
    async fn a_list_says_who_reads_its_channel() {
        let (live, mut shown) = broadcast::channel(8);
        let names = Arc::<RwLock<Names>>::default();
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "bob"}],
            "private_channels": [{"id": "20", "type": 3, "recipient_ids": ["2"]}],
        });
        let tracker = Tracker::from_ready("1".into(), &ready, names.clone());
        let mut lists = MemberLists::new(Vec::new(), live, names, Presence::Online);
        let mut told = || match shown.try_recv() {
            Ok(Live::Members {
                channel, readers, ..
            }) => (channel, readers),
            _ => panic!("no member list"),
        };
        lists.shown = Some(MemberList::new("10".into(), "11".into(), "everyone".into()));
        lists.update(&tracker, &sync("everyone"));
        let everyone = Some(("10".to_owned(), "everyone".to_owned()));
        assert_eq!(told(), ("11".to_owned(), everyone.clone()));
        lists.shown.as_mut().unwrap().show_for("12");
        lists.publish(&tracker);
        assert_eq!(told(), ("12".to_owned(), everyone));
        lists.group = Some("20".into());
        lists.publish_group(&tracker);
        assert_eq!(told(), ("20".to_owned(), None));
    }

    #[tokio::test]
    async fn this_account_shows_the_presence_it_set() {
        let (live, mut shown) = broadcast::channel(8);
        let names = Arc::<RwLock<Names>>::default();
        let tracker = Tracker::from_ready("2".into(), &json!({}), names.clone());
        let mut lists = MemberLists::new(Vec::new(), live, names, Presence::Offline);
        lists.shown = Some(MemberList::new("10".into(), "11".into(), "everyone".into()));
        // Invisible, the account is listed online, as Discord sends it.
        let mut sync = sync("everyone");
        sync["ops"][0]["items"][1]["member"]["presence"] = json!({"status": "online"});
        lists.update(&tracker, &sync);
        let mut presence = || match shown.try_recv() {
            Ok(Live::Members { members, .. }) => members[0].presence,
            _ => panic!("no member list"),
        };
        assert_eq!(presence(), Presence::Offline);
        lists.own_presence(&tracker, Presence::Idle);
        assert_eq!(presence(), Presence::Idle);
    }
}
