//! Member Export: every member of a server, collected through this
//! account's connection; see [`crate::member_harvest`].

use std::{sync::atomic::AtomicBool, time::Duration};

use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::{Discord, Request, SEARCH_TIMEOUT};
use crate::{
    api::MembersSearch,
    member_harvest::{self, Asked, Found, Harvest, Options, PAGE, Page, Source},
    ready::permission,
};

/// How long the member list's rows may take to come.
const ROWS_TIMEOUT: Duration = Duration::from_secs(10);

/// The permissions that let an account list a server's members as its
/// moderators do.
const MODERATOR: u64 = permission::MANAGE_GUILD
    | permission::KICK_MEMBERS
    | permission::BAN_MEMBERS
    | permission::MANAGE_ROLES;

/// What a collection asks of this account's connection.
struct Asker<'a> {
    discord: &'a Discord,
    guild: &'a str,
    channel: Option<&'a str>,
    /// Whether the member list's rows were asked for, so the usual ones
    /// are asked for again after.
    walked: bool,
}

impl Source for Asker<'_> {
    async fn query(&mut self, query: &str) -> Asked {
        let (reply, answer) = oneshot::channel();
        let asked = self.discord.requests.send(Request::Harvest {
            guild: self.guild.to_owned(),
            query: query.to_owned(),
            reply,
        });
        if asked.is_err() {
            return Asked::Failed;
        }
        match tokio::time::timeout(SEARCH_TIMEOUT, answer).await {
            Ok(Ok(Some(members))) => Asked::Found(members),
            Ok(Ok(None)) => Asked::Held,
            _ => Asked::Failed,
        }
    }

    async fn rows(&mut self, from: usize) -> Option<Vec<Value>> {
        let channel = self.channel?;
        let (reply, answer) = oneshot::channel();
        self.discord
            .requests
            .send(Request::ListRows {
                guild: self.guild.to_owned(),
                channel: channel.to_owned(),
                from: Some(from),
                reply,
            })
            .ok()?;
        self.walked = true;
        tokio::time::timeout(ROWS_TIMEOUT, answer)
            .await
            .ok()?
            .ok()?
    }

    async fn page(&mut self, after: Option<&(u64, String)>) -> Page {
        let mut body = json!({"or_query": {}, "and_query": {}, "limit": PAGE});
        if let Some((joined, user)) = after {
            body["after"] = json!({"guild_joined_at": joined, "user_id": user});
        }
        match self.discord.members_search(self.guild, &body).await {
            Ok(MembersSearch::Found(found)) => {
                Page::Found(found["members"].as_array().cloned().unwrap_or_default())
            }
            Ok(MembersSearch::Indexing(wait)) => {
                Page::Indexing(Duration::from_secs_f64(wait.clamp(1.0, 60.0)))
            }
            Err(error) => {
                tracing::info!(%error, "Member Export: members-search refused, searching names");
                Page::Refused
            }
        }
    }
}

impl Discord {
    /// Whether this account may list `guild`'s members as its moderators
    /// do: Manage Server, Kick, Ban or Manage Roles.
    pub fn may_list_members(&self, guild: &str) -> bool {
        let snapshot = self.snapshots.borrow().clone();
        let Some(me) = snapshot.user_id.as_deref() else {
            return false;
        };
        let roles = self.roles(guild, me);
        snapshot
            .servers
            .iter()
            .find(|marked| marked.server.id == guild)
            .is_some_and(|marked| marked.server.server_permissions(me, &roles) & MODERATOR != 0)
    }

    /// How many members Discord says `guild` has, roughly.
    pub fn member_count(&self, guild: &str) -> Option<u64> {
        self.snapshots
            .borrow()
            .servers
            .iter()
            .find(|marked| marked.server.id == guild)
            .and_then(|marked| marked.server.member_count)
    }

    /// The members of `guild` BACKCORD already knows of: those the member
    /// lists, messages and voice channels showed.
    fn known_found(&self, guild: &str) -> Vec<Found> {
        let names = self.read_names();
        names
            .known_members(guild)
            .into_iter()
            .map(|user| Found {
                username: names.username(&user).unwrap_or_default().to_owned(),
                global_name: names.user_name(&user).map(str::to_owned),
                nick: names.nickname(guild, &user).map(str::to_owned),
                bot: names.is_bot(&user),
                id: user,
                ..Found::default()
            })
            .collect()
    }

    /// Collects every member of `guild` this account can get into
    /// `harvest`, carrying on from where it stopped, until done or
    /// `stop`; `progress` hears how far it got. `channel`, one of its
    /// channels, has its member list's rows asked for too.
    pub async fn collect_members(
        &self,
        guild: &str,
        channel: Option<&str>,
        harvest: &mut Harvest,
        stop: &AtomicBool,
        progress: &(dyn Fn(&Harvest) + Send + Sync),
    ) {
        if harvest.is_empty() {
            for member in self.known_found(guild) {
                harvest.add(member);
            }
        }
        let options = Options {
            moderator: self.may_list_members(guild),
            every: member_harvest::EVERY,
            held: member_harvest::HELD,
        };
        let mut asker = Asker {
            discord: self,
            guild,
            channel,
            walked: false,
        };
        member_harvest::run(&mut asker, harvest, options, stop, progress).await;
        // The member list on screen gets its usual rows again.
        if asker.walked
            && let Some(channel) = channel
        {
            let (reply, _) = oneshot::channel();
            let _ = self.requests.send(Request::ListRows {
                guild: guild.to_owned(),
                channel: channel.to_owned(),
                from: None,
                reply,
            });
        }
    }
}
