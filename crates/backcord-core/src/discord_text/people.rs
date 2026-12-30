//! Members and Invites in a Discord server's settings: searching its
//! members as Discord's client does, a chunk at a time, and listing,
//! revoking and pausing its invites. See "Members" and "Invites" in
//! docs/discord/server-settings.md.

use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use backcord_discord::{
    api::MembersSearch,
    mfa::Cancelled,
    server_settings::{FoundMember, Invite, parse_members_search},
};
use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::{channels::SEARCH_PAUSE, commands::NOT_DISCORD, *};
use crate::chat::{
    AppCommand, AppCommands, ApplicationStatus, ApplicationsAction, BulkAction, CommandOverwrite,
    InvitesAction, JoinMethod, JoinRequest, ListedMember, Made, MemberLookup, MemberSignal,
    MembersQuery, ModViewMessage, ModViewMessages, RoleMember, ServerApp, ServerInvite, Webhook,
    WebhooksAction,
};

/// How many values Discord takes in one of a search's queries.
const QUERY_VALUES: usize = 10;

/// How many members a role is given to at once, as Add Members does.
const ROLE_CHUNK: usize = 30;

/// How many times Members asks again while Discord indexes the server, as
/// Discord's client does.
const INDEXING_RETRIES: usize = 3;

/// Discord's member flags for a name, bio or server tag AutoMod
/// quarantined.
const QUARANTINED: u64 = 128 | 256 | 1024;

/// Discord's member flag for one a moderator let past the server's
/// verification, `BYPASSES_VERIFICATION`.
const BYPASSES: u64 = 4;

/// Unusual DMs count for two days after Discord last saw them.
const UNUSUAL_DMS_MS: u64 = 2 * 86_400_000;

/// The counts Prune asked for as its choices changed.
#[derive(Default)]
struct PruneCounts {
    /// How many it asked for.
    asked: u64,
    /// When it last asked.
    at: Option<Instant>,
}

static PRUNE_COUNTS: Mutex<PruneCounts> = Mutex::new(PruneCounts { asked: 0, at: None });

impl PruneCounts {
    /// Another count, asked for at `now`: its number, and whether it waits
    /// for more changes first, as one coming right after another does.
    fn next(&mut self, now: Instant) -> (u64, bool) {
        let waits = self
            .at
            .is_some_and(|at| now.saturating_duration_since(at) < SEARCH_PAUSE);
        self.asked += 1;
        self.at = Some(now);
        (self.asked, waits)
    }
}

fn prune_counts() -> MutexGuard<'static, PruneCounts> {
    PRUNE_COUNTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Searches members or acts on invites, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let command = match command {
        Command::Discord(DiscordCommand::MembersBulk {
            server,
            users,
            action,
        }) => {
            bulk(discord, events, server, users, action);
            return None;
        }
        Command::Discord(DiscordCommand::Webhooks { server, action }) => {
            webhooks(discord, events, server, action);
            return None;
        }
        Command::Discord(DiscordCommand::ChannelInvites { room, revoke }) => {
            channel_invites(discord, events, room, revoke);
            return None;
        }
        Command::Discord(DiscordCommand::ChannelWebhooks { room, action }) => {
            channel_webhooks(discord, events, room, action);
            return None;
        }
        Command::Discord(DiscordCommand::Applications { server, action }) => {
            applications(discord, events, server, action);
            return None;
        }
        Command::Discord(DiscordCommand::Insights { server, tab }) => {
            insights(discord, events, server, tab);
            return None;
        }
        Command::Discord(DiscordCommand::Sounds { server, action }) => {
            super::expressions::sounds(discord, events, server, *action);
            return None;
        }
        Command::Discord(DiscordCommand::MembersByList { server, entries }) => {
            by_list(discord, events, server, entries);
            return None;
        }
        Command::Discord(DiscordCommand::ModView { server, user }) => {
            mod_view(discord, events, server, user);
            return None;
        }
        Command::Discord(DiscordCommand::Prune {
            server,
            days,
            roles,
            prune,
        }) => {
            let Some((discord, guild)) = discord.ok().zip(discord::parse_server(&server)) else {
                let _ = events.send(Event::Pruned {
                    server,
                    days,
                    roles,
                    prune,
                    result: Err(discord.err().unwrap_or(NOT_DISCORD).to_owned()),
                });
                return None;
            };
            let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
            // Roles ticked one after another cost a count for the first and
            // one for them all: the dialog takes no other's.
            let count = (!prune).then(|| prune_counts().next(Instant::now()));
            tokio::spawn(async move {
                if let Some((number, true)) = count {
                    tokio::time::sleep(SEARCH_PAUSE).await;
                    if prune_counts().asked != number {
                        return;
                    }
                }
                let result = if prune {
                    discord
                        .stepping_up(|| discord.prune(&guild, days, &roles))
                        .await
                } else {
                    discord.prune_count(&guild, days, &roles).await.map(Some)
                }
                .map_err(|error| {
                    tracing::info!(error = format!("{error:#}"), "Discord didn't prune");
                    format!("Couldn't prune: {error}")
                });
                let _ = events.send(Event::Pruned {
                    server,
                    days,
                    roles,
                    prune,
                    result,
                });
            });
            return None;
        }
        other => other,
    };
    let (server, work) = match command {
        Command::Discord(DiscordCommand::Members { server, query }) => (server, Ok(query)),
        Command::Discord(DiscordCommand::Invites { server, action }) => (server, Err(action)),
        other => return Some(other),
    };
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        let _ = events.send(match work {
            Ok(query) => Event::MembersFound {
                server,
                query,
                result: Err(why),
            },
            Err(action) => refused(server, action, why),
        });
        return None;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        match work {
            Ok(query) => {
                let result = members(&discord, &guild, &server, &query, &events).await;
                let _ = events.send(Event::MembersFound {
                    server,
                    query,
                    result,
                });
            }
            Err(action) => {
                let event = invites(&discord, &guild, server, action).await;
                let _ = events.send(event);
            }
        }
    });
    None
}

/// Does `action` to each of `users`, counting those Discord took it for:
/// a ban with Discord's bulk ban, the rest one member after another, as
/// Discord's client does, each confirmed with two-factor authentication
/// when the server asks for it. Cancelling that ends it there, those not
/// reached counted as failed, rather than asking again for each.
fn bulk(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    server: String,
    users: Vec<String>,
    action: BulkAction,
) {
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        let _ = events.send(Event::MembersBulkDone {
            server,
            action,
            succeeded: 0,
            failed: users,
            why: Some(why),
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        let mut why: Option<String> = None;
        let mut say = |error: &anyhow::Error| {
            why.get_or_insert_with(|| error.to_string());
        };
        let refused: Vec<String> = match &action {
            BulkAction::Ban {
                delete_seconds,
                reason,
            } => discord
                .stepping_up(|| discord.bulk_ban(&guild, &users, *delete_seconds, reason))
                .await
                .map_or_else(
                    |error| {
                        tracing::info!(error = format!("{error:#}"), "Discord banned none");
                        say(&error);
                        users.clone()
                    },
                    |banned| {
                        let missed = |user: &&String| !banned.contains(user);
                        users.iter().filter(missed).cloned().collect()
                    },
                ),
            BulkAction::Roles { add, remove } => {
                let mut refused: Vec<&String> = Vec::new();
                let mut cancelled = false;
                'add: for (at, role) in add.iter().enumerate() {
                    for (done, chunk) in users.chunks(ROLE_CHUNK).enumerate() {
                        let given = discord
                            .stepping_up(|| discord.add_role_members(&guild, role, chunk))
                            .await;
                        if let Err(error) = given {
                            tracing::info!(error = format!("{error:#}"), "a role wasn't given");
                            say(&error);
                            if error.is::<Cancelled>() {
                                cancelled = true;
                                // Those given the last role have all of it.
                                let last = at + 1 == add.len() && remove.is_empty();
                                let from = if last { done * ROLE_CHUNK } else { 0 };
                                refused.extend(&users[from..]);
                                break 'add;
                            }
                            refused.extend(chunk);
                        }
                    }
                }
                'remove: for (at, user) in users.iter().enumerate() {
                    if cancelled {
                        break;
                    }
                    for role in remove {
                        let taken = discord
                            .stepping_up(|| discord.member_role(&guild, user, role, false))
                            .await;
                        if let Err(error) = taken {
                            tracing::info!(error = format!("{error:#}"), "a role wasn't taken");
                            say(&error);
                            if error.is::<Cancelled>() {
                                refused.extend(&users[at..]);
                                break 'remove;
                            }
                            refused.push(user);
                        }
                    }
                }
                users
                    .iter()
                    .filter(|user| refused.contains(user))
                    .cloned()
                    .collect()
            }
            _ => {
                let mut refused = Vec::new();
                for (at, user) in users.iter().enumerate() {
                    let result = match &action {
                        BulkAction::Kick { reason } => {
                            discord
                                .stepping_up(|| discord.kick(&guild, user, reason))
                                .await
                        }
                        BulkAction::Timeout { until_ms, reason } => {
                            discord
                                .stepping_up(|| {
                                    discord.time_out(&guild, user, Some(*until_ms), reason)
                                })
                                .await
                        }
                        _ => {
                            discord
                                .stepping_up(|| discord.time_out(&guild, user, None, ""))
                                .await
                        }
                    };
                    if let Err(error) = result {
                        tracing::info!(error = format!("{error:#}"), "a member wasn't changed");
                        say(&error);
                        if error.is::<Cancelled>() {
                            refused.extend(users[at..].iter().cloned());
                            break;
                        }
                        refused.push(user.clone());
                    }
                }
                refused
            }
        };
        let _ = events.send(Event::MembersBulkDone {
            server,
            action,
            succeeded: users.len() - refused.len(),
            failed: refused,
            why,
        });
    });
}

/// Finds the members Select by List names: ids ten at a time, names one
/// by one, each matching a username, display name or nickname exactly.
fn by_list(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    server: String,
    entries: Vec<String>,
) {
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        let _ = events.send(Event::MembersListed {
            server,
            entries,
            result: Err(why),
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        let result = lookup(&discord, &guild, &server, &entries, &events).await;
        let _ = events.send(Event::MembersListed {
            server,
            entries,
            result,
        });
    });
}

async fn lookup(
    discord: &Discord,
    guild: &str,
    server: &str,
    entries: &[String],
    events: &UnboundedSender<Event>,
) -> Result<MemberLookup, String> {
    let (ids, names): (Vec<&String>, Vec<&String>) =
        entries.iter().partition(|entry| is_user_id(entry));
    let mut found: Vec<ListedMember> = Vec::new();
    for chunk in ids.chunks(QUERY_VALUES) {
        let query = MembersQuery {
            text: chunk
                .iter()
                .map(|id| id.as_str())
                .collect::<Vec<_>>()
                .join(","),
            limit: QUERY_VALUES,
            ..MembersQuery::default()
        };
        let (members, _) = members(discord, guild, server, &query, events).await?;
        found.extend(members);
    }
    let mut unmatched: Vec<String> = ids
        .iter()
        .filter(|id| !found.iter().any(|member| member.person.id == ***id))
        .map(|id| format!("{id} (not a member of this server)"))
        .collect();
    for name in names {
        let query = MembersQuery {
            text: format!("{name},"),
            limit: 25,
            ..MembersQuery::default()
        };
        let (members, _) = found_members(discord, guild, server, &query, events).await?;
        let mut exact = members.into_iter().filter(|member| goes_by(member, name));
        match (exact.next(), exact.next()) {
            (Some(member), None) => {
                let member = listed(member, crate::clock::now_ms());
                if !found
                    .iter()
                    .any(|known| known.person.id == member.person.id)
                {
                    found.push(member);
                }
            }
            (Some(_), Some(_)) => unmatched.push(format!("{name} (matches more than one member)")),
            (None, _) => unmatched.push(format!("{name} (no member found)")),
        }
    }
    Ok(MemberLookup { found, unmatched })
}

/// Whether `name` is one of a member's names, whatever its capitals: their
/// username, their display name or their nickname, which hides the display
/// name in the list.
fn goes_by(member: &FoundMember, name: &str) -> bool {
    let name = name.to_lowercase();
    [
        Some(&member.user.username),
        member.user.global_name.as_ref(),
        member.nick.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|known| known.to_lowercase() == name)
}

/// A Discord user id, 17 to 19 digits.
fn is_user_id(term: &str) -> bool {
    (17..=19).contains(&term.len()) && term.bytes().all(|byte| byte.is_ascii_digit())
}

/// What an invites action answers when it fails.
fn refused(server: String, action: InvitesAction, why: String) -> Event {
    match action {
        InvitesAction::Reload => Event::InvitesLoaded {
            server,
            result: Err(why),
        },
        InvitesAction::Revoke(code) => Event::InviteRevoked {
            server,
            code,
            result: Err(why),
        },
        InvitesAction::Pause { .. } => Event::ServerPaused {
            server,
            result: Err(why),
        },
    }
}

async fn invites(discord: &Discord, guild: &str, server: String, action: InvitesAction) -> Event {
    match action {
        InvitesAction::Reload => Event::InvitesLoaded {
            server,
            result: list(discord, guild).await,
        },
        InvitesAction::Revoke(code) => {
            let result = discord
                .stepping_up(|| discord.revoke_invite(&code))
                .await
                .map_err(|error| {
                    tracing::info!(error = format!("{error:#}"), "Discord kept an invite");
                    format!("Couldn't revoke the invite: {error}")
                });
            Event::InviteRevoked {
                server,
                code,
                result,
            }
        }
        InvitesAction::Pause {
            invites,
            dms,
            hours,
            kept,
        } => {
            let result = discord
                .stepping_up(|| discord.pause_server(guild, invites, dms, hours, kept))
                .await
                .map_err(|error| {
                    tracing::info!(error = format!("{error:#}"), "Discord didn't pause");
                    format!("Couldn't save the security actions: {error}")
                });
            Event::ServerPaused { server, result }
        }
    }
}

/// A server's invites, as Invites lists them.
pub(super) async fn list(discord: &Discord, guild: &str) -> Result<Vec<ServerInvite>, String> {
    discord
        .guild_invites(guild)
        .await
        .map(|invites| invites.into_iter().map(invite).collect())
        .map_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "could not fetch invites");
            format!("Discord didn't send the invites: {error}")
        })
}

fn invite(invite: Invite) -> ServerInvite {
    ServerInvite {
        code: invite.code,
        // Invites name the inviter by username, as Discord's list does.
        inviter: invite.inviter.map(|user| RoleMember {
            id: user.id,
            name: user.username,
            username: None,
            avatar: user.avatar,
        }),
        channel: invite
            .channel
            .map(|(_, name)| format!("#{name}"))
            .unwrap_or_default(),
        uses: invite.uses,
        max_uses: invite.max_uses,
        expires: invite.expires,
        roles: invite.roles,
        bypass: invite.bypass,
    }
}

/// A chunk of members for `query`, asking again while Discord indexes the
/// server.
pub(super) async fn members(
    discord: &Discord,
    guild: &str,
    server: &str,
    query: &MembersQuery,
    events: &UnboundedSender<Event>,
) -> Result<(Vec<ListedMember>, Option<u64>), String> {
    let (found, total) = found_members(discord, guild, server, query, events).await?;
    let now = crate::clock::now_ms();
    let members = found.into_iter().map(|member| listed(member, now));
    Ok((members.collect(), total))
}

/// The same chunk with every name Discord has for them.
async fn found_members(
    discord: &Discord,
    guild: &str,
    server: &str,
    query: &MembersQuery,
    events: &UnboundedSender<Event>,
) -> Result<(Vec<FoundMember>, Option<u64>), String> {
    let body = search_body(query);
    for attempt in 0..=INDEXING_RETRIES {
        let found = discord
            .members_search(guild, &body)
            .await
            .map_err(|error| {
                tracing::warn!(error = format!("{error:#}"), "could not search members");
                format!("Discord didn't send the members: {error}")
            })?;
        match found {
            MembersSearch::Found(found) => {
                return Ok(parse_members_search(&found));
            }
            MembersSearch::Indexing(wait) if attempt < INDEXING_RETRIES => {
                let _ = events.send(Event::MembersIndexing {
                    server: server.to_owned(),
                    query: query.clone(),
                });
                tokio::time::sleep(Duration::from_secs_f64(wait.clamp(0.0, 60.0))).await;
            }
            MembersSearch::Indexing(_) => break,
        }
    }
    Err("Discord is still indexing the server's members. Try again in a while.".to_owned())
}

/// How many of a member's newest messages Mod View shows.
const MOD_VIEW_MESSAGES: usize = 10;

/// Mod View's member: Discord's member search for their id, as Members
/// asks it, and the server's message search for what they wrote, newest
/// first, both at once.
fn mod_view(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    server: String,
    user: String,
) {
    let Some((discord, guild)) = discord.ok().zip(discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        let _ = events.send(Event::ModViewLoaded {
            server,
            user,
            member: Err(why.clone()),
            messages: Err(why),
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        let query = MembersQuery {
            text: user.clone(),
            limit: 1,
            ..MembersQuery::default()
        };
        let found = members(&discord, &guild, &server, &query, &events);
        let from = format!("from:{user}");
        let searched = discord.search(
            &guild,
            None,
            &from,
            backcord_discord::search::Sort::Newest,
            0,
            &|| {},
        );
        let (found, searched) = tokio::join!(found, searched);
        let member =
            found.map(|(members, _)| members.into_iter().find(|member| member.person.id == user));
        let messages = match searched {
            Ok(backcord_discord::service::Searched::Found(page)) => {
                let hits = super::render::hits_in(&discord, &guild, &page.messages, &[]);
                Ok(ModViewMessages {
                    total: page.total,
                    recent: hits
                        .into_iter()
                        .take(MOD_VIEW_MESSAGES)
                        .map(|hit| ModViewMessage {
                            room: hit.room,
                            item: hit.message.item,
                            body: hit.message.body,
                            time: hit.message.time,
                            files: hit.message.attachments.len(),
                        })
                        .collect(),
                })
            }
            Ok(backcord_discord::service::Searched::Indexing) => {
                Err("Before searching, we need to index this server. Give us a bit.".to_owned())
            }
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not search their messages"
                );
                Err(format!("Discord didn't send their messages: {error}"))
            }
        };
        let _ = events.send(Event::ModViewLoaded {
            server,
            user,
            member,
            messages,
        });
    });
}

/// Discord's `members-search` body for `query`: names and ids typed,
/// split at commas, in its `and_query`, as Discord's client sends them.
pub(super) fn search_body(query: &MembersQuery) -> Value {
    let mut and = Map::new();
    let text = query.text.trim();
    // Discord's client ignores a single character.
    if text.chars().count() > 1 {
        let (ids, names): (Vec<&str>, Vec<&str>) = text
            .split(',')
            .map(str::trim)
            .filter(|term| !term.is_empty())
            .partition(|term| is_user_id(term));
        if !names.is_empty() {
            and.insert("usernames".into(), json!({ "or_query": names }));
        }
        if !ids.is_empty() {
            and.insert("user_id".into(), json!({ "or_query": ids }));
        }
    }
    let mut or = Map::new();
    filter_body(&query.filter, &mut and, &mut or);
    let mut body = json!({"or_query": or, "and_query": and, "limit": query.chunk()});
    if query.sort != 0 {
        body["sort"] = json!(query.sort);
    }
    if let Some((joined, user)) = &query.after {
        body["after"] = json!({"guild_joined_at": joined, "user_id": user});
    }
    body
}

/// Members' filters in a search's queries: the roles held, all of them,
/// the times joined as ranges (Discord's account age by the ids it made
/// then), the join methods, and the signals, any of them.
fn filter_body(
    filter: &crate::chat::MembersFilter,
    and: &mut Map<String, Value>,
    or: &mut Map<String, Value>,
) {
    if !filter.roles.is_empty() {
        and.insert("role_ids".into(), json!({ "and_query": filter.roles }));
    }
    if let Some(since) = filter.joined_since {
        and.insert("guild_joined_at".into(), json!({"range": {"gte": since}}));
    }
    if let Some(since) = filter.created_since {
        // Discord's ids count milliseconds from 2015, 22 bits up.
        let id = since.saturating_sub(1_420_070_400_000) << 22;
        let user = and.entry("user_id").or_insert_with(|| json!({}));
        user["range"] = json!({"gte": id.to_string()});
    }
    if !filter.join_methods.is_empty() {
        and.insert(
            "join_source_type".into(),
            json!({ "or_query": filter.join_methods }),
        );
    }
    if !filter.signals.is_empty() {
        let mut signals = Map::new();
        for signal in &filter.signals {
            let (key, value) = match signal {
                MemberSignal::UnusualDms => (
                    "unusual_dm_activity_until",
                    json!({"range": {"gte": filter.now.saturating_sub(UNUSUAL_DMS_MS)}}),
                ),
                MemberSignal::TimedOut => (
                    "communication_disabled_until",
                    json!({"range": {"gte": filter.now}}),
                ),
                MemberSignal::Spammer => ("unusual_account_activity", json!(true)),
                MemberSignal::Quarantined => ("automod_quarantined_username", json!(true)),
            };
            signals.insert(key.into(), value);
        }
        or.insert("safety_signals".into(), Value::Object(signals));
    }
}

/// A found member as Members lists them, with their name here.
fn listed(member: FoundMember, now: u64) -> ListedMember {
    let user = member.user;
    let shows = |name: &String| !backcord_discord::ready::blank_name(name);
    let name = backcord_discord::local_names::held(&user.id)
        .map(str::to_owned)
        .or(member.nick.filter(shows))
        .or(user.global_name.filter(shows))
        .unwrap_or_else(|| user.username.clone());
    let joined_by = match member.join_source {
        1 => JoinMethod::Bot,
        2 => JoinMethod::Integration(member.integration),
        3 => JoinMethod::Discovery,
        4 => JoinMethod::Hub,
        5 => member
            .invite_code
            .map_or(JoinMethod::Unknown, JoinMethod::Invite),
        6 => member
            .invite_code
            .map_or(JoinMethod::Unknown, JoinMethod::Vanity),
        7 => JoinMethod::Manual(member.invite_code),
        8 => JoinMethod::LinkedChannel,
        _ => JoinMethod::Unknown,
    };
    ListedMember {
        person: RoleMember {
            id: user.id,
            username: (name != user.username).then_some(user.username),
            name,
            avatar: user.avatar,
        },
        roles: member.roles,
        joined: member.joined_at,
        timed_out_until: member.timed_out_until,
        unusual_dms: member.unusual_dms_until + UNUSUAL_DMS_MS >= now
            && member.unusual_dms_until != 0,
        spammer: member.spammer,
        bot: member.bot,
        quarantined: member.flags & QUARANTINED != 0,
        pending: member.pending,
        bypassed: member.flags & BYPASSES != 0,
        joined_by,
    }
}

/// Channels' invites: of two revoked quickly, the list after the first
/// mustn't come last.
static REVOKES: super::expressions::Turns = super::expressions::Turns::new();

/// Revokes a channel's invite, if asked, then lists the channel's.
fn channel_invites(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    room: String,
    revoke: Option<String>,
) {
    let place = discord::parse_room(&room)
        .map(|(guild, channel)| (discord::server_id(guild), channel.to_owned()));
    let Some((discord, (server, channel))) = discord.ok().zip(place) else {
        let _ = events.send(Event::ChannelInvitesLoaded {
            room,
            result: Err(discord.err().unwrap_or(NOT_DISCORD).to_owned()),
        });
        return;
    };
    let (discord, events) = (discord.clone(), events.clone());
    REVOKES.spawn(async move {
        let revoked = match &revoke {
            Some(code) => discord
                .stepping_up(|| discord.revoke_invite(code))
                .await
                .map_err(|error| {
                    tracing::info!(error = format!("{error:#}"), "Discord kept an invite");
                    format!("Couldn't revoke the invite: {error}")
                }),
            None => Ok(()),
        };
        // It goes from the list even when Discord then doesn't list them.
        if let (Ok(()), Some(code)) = (&revoked, revoke) {
            let _ = events.send(Event::InviteRevoked {
                server,
                code,
                result: Ok(()),
            });
        }
        let result = match revoked {
            Ok(()) => discord
                .channel_invites(&channel)
                .await
                .map(|invites| invites.into_iter().map(invite).collect())
                .map_err(|error| {
                    tracing::warn!(error = format!("{error:#}"), "could not fetch invites");
                    format!("Discord didn't send the invites: {error}")
                }),
            Err(error) => Err(error),
        };
        let _ = events.send(Event::ChannelInvitesLoaded { room, result });
    });
}

/// Logs a refusal whole. The page says apart whether a change was refused
/// or only the list after it: one that went through isn't to be tried again.
fn logged(error: &anyhow::Error) {
    tracing::info!(
        error = format!("{error:#}"),
        "Discord refused a server settings call"
    );
}

/// Makes, changes or deletes a channel's webhook, if asked, then lists the
/// channel's.
fn channel_webhooks(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    room: String,
    action: Option<WebhooksAction>,
) {
    let channel = discord::parse_room(&room).map(|(_, channel)| channel.to_owned());
    let Some((discord, channel)) = discord.ok().zip(channel) else {
        let _ = events.send(Event::ChannelWebhooksLoaded {
            room,
            result: Err(discord.err().unwrap_or(NOT_DISCORD).to_owned()),
        });
        return;
    };
    let (discord, events) = (discord.clone(), events.clone());
    tokio::spawn(async move {
        let done = match &action {
            Some(action) => {
                discord
                    .stepping_up(|| change_webhook(&discord, action))
                    .await
            }
            None => Ok(None),
        };
        let result = match webhooks_after(done, || discord.channel_webhooks(&channel)).await {
            Ok(Listed::Only(hook)) => {
                let _ = events.send(Event::Made {
                    place: room,
                    made: Box::new(Made::Webhook(hook)),
                });
                return;
            }
            Ok(Listed::All(hooks)) => Ok(hooks),
            Err(why) => Err(why),
        };
        let _ = events.send(Event::ChannelWebhooksLoaded { room, result });
    });
}

/// The webhooks `list` gives after a change, or the one made when it's
/// refused; or why the change or the list was.
async fn webhooks_after<F>(
    done: anyhow::Result<Option<Webhook>>,
    list: impl FnMut() -> F,
) -> Result<Listed<Vec<Webhook>, Webhook>, String>
where
    F: Future<Output = anyhow::Result<Vec<backcord_discord::service::Webhook>>>,
{
    let made = done.map_err(|error| {
        logged(&error);
        format!("Couldn't change the webhooks: {error}")
    })?;
    match listed_after(made, LIST_AGAIN, list).await {
        Ok(Listed::All(hooks)) => Ok(Listed::All(hooks.into_iter().map(webhook).collect())),
        Ok(Listed::Only(hook)) => Ok(Listed::Only(hook)),
        Err(error) => {
            logged(&error);
            Err(format!("Discord didn't send the webhooks: {error}"))
        }
    }
}

/// What Webhooks or a channel's Integrations asks of Discord, giving the
/// webhook it made.
async fn change_webhook(
    discord: &Discord,
    action: &WebhooksAction,
) -> anyhow::Result<Option<Webhook>> {
    match action {
        WebhooksAction::Create { channel, name } => discord
            .create_webhook(channel, name)
            .await
            .map(|made| made.map(webhook)),
        WebhooksAction::Edit {
            id,
            name,
            channel,
            avatar,
        } => {
            let avatar = avatar.as_ref().map(|avatar| match avatar {
                Some((mime, data)) => Value::String(format!(
                    "data:{mime};base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(data)
                )),
                None => Value::Null,
            });
            discord
                .edit_webhook(id, name.as_deref(), channel.as_deref(), avatar.as_ref())
                .await
                .map(|()| None)
        }
        WebhooksAction::Delete(id) => discord.delete_webhook(id).await.map(|()| None),
        // A server's; see `webhooks`.
        WebhooksAction::LoadApps
        | WebhooksAction::RemoveApp(_)
        | WebhooksAction::LoadCommands(_)
        | WebhooksAction::SaveCommandPermissions { .. } => Ok(None),
    }
}

/// Makes, changes or deletes a webhook, then lists the server's again.
fn webhooks(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    server: String,
    action: WebhooksAction,
) {
    let Some((discord, guild)) = discord.ok().zip(discord::parse_server(&server)) else {
        let refused = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        // Command Permissions waits for its own answer.
        let _ = events.send(match action {
            WebhooksAction::LoadCommands(app)
            | WebhooksAction::SaveCommandPermissions { app, .. } => Event::AppCommandsLoaded {
                server,
                app,
                result: Err(refused),
            },
            _ => Event::WebhooksLoaded {
                server,
                result: Err(refused),
            },
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        // Command Permissions: an app's commands, after replacing who may
        // use one.
        if let WebhooksAction::LoadCommands(app)
        | WebhooksAction::SaveCommandPermissions { app, .. } = &action
        {
            let done = match &action {
                WebhooksAction::SaveCommandPermissions {
                    command,
                    overwrites,
                    ..
                } => {
                    let overwrites: Vec<_> = overwrites
                        .iter()
                        .map(
                            |overwrite| backcord_discord::server_settings::CommandOverwrite {
                                id: overwrite.id.clone(),
                                kind: overwrite.kind,
                                allowed: overwrite.allowed,
                            },
                        )
                        .collect();
                    discord
                        .stepping_up(|| {
                            discord.set_command_permissions(&guild, app, command, &overwrites)
                        })
                        .await
                }
                _ => Ok(()),
            };
            let result = match done {
                Ok(()) => discord
                    .app_commands(&guild, app)
                    .await
                    .map(|commands| app_commands(&discord, &guild, commands))
                    .map_err(|error| {
                        logged(&error);
                        format!("Discord didn't send the command permissions: {error}")
                    }),
                Err(error) => {
                    logged(&error);
                    Err(format!("Couldn't change the command permissions: {error}"))
                }
            };
            let _ = events.send(Event::AppCommandsLoaded {
                server,
                app: app.clone(),
                result,
            });
            return;
        }
        // Bots and Apps: the apps, after removing one, whose webhooks go
        // with it.
        if let WebhooksAction::LoadApps | WebhooksAction::RemoveApp(_) = &action {
            let done = match &action {
                WebhooksAction::RemoveApp(id) => {
                    discord
                        .stepping_up(|| discord.remove_integration(&guild, id))
                        .await
                }
                _ => Ok(()),
            };
            let result = match done {
                Ok(()) => discord
                    .server_apps(&guild)
                    .await
                    .map(|apps| apps.into_iter().map(server_app).collect())
                    .map_err(|error| {
                        logged(&error);
                        format!("Discord didn't send the apps: {error}")
                    }),
                Err(error) => {
                    logged(&error);
                    Err(format!("Couldn't change the apps: {error}"))
                }
            };
            // A refusal stays on the page, which the webhooks' list
            // would clear.
            let refused = result.is_err();
            let _ = events.send(Event::ServerAppsLoaded {
                server: server.clone(),
                result,
            });
            if refused || action == WebhooksAction::LoadApps {
                return;
            }
        }
        let done = discord
            .stepping_up(|| change_webhook(&discord, &action))
            .await;
        let result = match webhooks_after(done, || discord.webhooks(&guild)).await {
            Ok(Listed::Only(hook)) => {
                let _ = events.send(Event::Made {
                    place: server,
                    made: Box::new(Made::Webhook(hook)),
                });
                return;
            }
            Ok(Listed::All(hooks)) => Ok(hooks),
            Err(why) => Err(why),
        };
        let _ = events.send(Event::WebhooksLoaded { server, result });
    });
}

/// Reads a tab of Server Insights.
fn insights(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    server: String,
    tab: crate::chat::InsightsTab,
) {
    let Some((discord, guild)) = discord.ok().zip(discord::parse_server(&server)) else {
        let _ = events.send(Event::InsightsLoaded {
            server,
            tab,
            result: Err(discord.err().unwrap_or(NOT_DISCORD).to_owned()),
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        let result = discord
            .insights(&guild, tab)
            .await
            .map(Box::new)
            .map_err(|error| format!("Couldn't read Server Insights: {error}"));
        let _ = events.send(Event::InsightsLoaded {
            server,
            tab,
            result,
        });
    });
}

/// Approves or rejects an application to join, then lists the pending
/// ones again, or lists a tab's.
fn applications(
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
    server: String,
    action: ApplicationsAction,
) {
    let status = match &action {
        ApplicationsAction::Load(status) => *status,
        ApplicationsAction::Decide { .. } => ApplicationStatus::Pending,
    };
    let Some((discord, guild)) = discord.ok().zip(discord::parse_server(&server)) else {
        let _ = events.send(Event::ApplicationsLoaded {
            server,
            status,
            result: Err(discord.err().unwrap_or(NOT_DISCORD).to_owned()),
        });
        return;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        let done = match &action {
            ApplicationsAction::Load(_) => Ok(()),
            ApplicationsAction::Decide { id, approve } => {
                discord
                    .stepping_up(|| discord.act_on_join_request(&guild, id, *approve))
                    .await
            }
        };
        let result = match done {
            Ok(()) => join_requests(&discord, &guild, status)
                .await
                .map_err(|error| {
                    logged(&error);
                    format!("Discord didn't send the applications: {error}")
                }),
            Err(error) => {
                logged(&error);
                Err(format!("Couldn't review the applications: {error}"))
            }
        };
        let _ = events.send(Event::ApplicationsLoaded {
            server,
            status,
            result,
        });
    });
}

/// A tab of a server's applications to join, and how many it has.
pub(super) async fn join_requests(
    discord: &Discord,
    guild: &str,
    status: ApplicationStatus,
) -> anyhow::Result<(Vec<JoinRequest>, u64)> {
    let (requests, total) = discord.join_requests(guild, status.discord()).await?;
    let requests = requests.into_iter().map(join_request).collect();
    Ok((requests, total))
}

/// An application to join as the core keeps it.
pub(super) fn join_request(request: backcord_discord::service::JoinRequest) -> JoinRequest {
    JoinRequest {
        id: request.id,
        user_id: request.user_id,
        user: request.user,
        username: request.username,
        avatar: request.avatar,
        created_ms: request.created_ms,
        answers: request.answers,
        rejection_reason: request.rejection_reason,
        reviewed_ms: request.reviewed_ms,
        reviewed_by: request.reviewed_by,
    }
}

/// A webhook as the core keeps it.
pub(super) fn webhook(hook: backcord_discord::service::Webhook) -> Webhook {
    Webhook {
        id: hook.id,
        name: hook.name,
        channel: hook.channel,
        kind: hook.kind,
        url: hook.url,
        avatar: hook.avatar,
        creator: hook.creator,
        created_ms: hook.created_ms,
        source_guild: hook.source_guild,
        source_channel: hook.source_channel,
    }
}

/// An app's commands and who may use them, with the names of the members
/// the permissions name.
fn app_commands(
    discord: &Discord,
    guild: &str,
    commands: backcord_discord::server_settings::AppCommands,
) -> AppCommands {
    let overwrites: Vec<(String, Vec<CommandOverwrite>)> = commands
        .overwrites
        .into_iter()
        .map(|(id, list)| {
            let list = list
                .into_iter()
                .map(|overwrite| CommandOverwrite {
                    id: overwrite.id,
                    kind: overwrite.kind,
                    allowed: overwrite.allowed,
                })
                .collect();
            (id, list)
        })
        .collect();
    let mut members: Vec<RoleMember> = vec![];
    for (_, list) in &overwrites {
        for overwrite in list.iter().filter(|overwrite| overwrite.kind == 2) {
            if !members.iter().any(|known| known.id == overwrite.id) {
                members.push(super::roles::member(discord, guild, overwrite.id.clone()));
            }
        }
    }
    AppCommands {
        commands: commands
            .commands
            .into_iter()
            .map(|command| AppCommand {
                id: command.id,
                name: command.name,
                description: command.description,
                required: command.required,
            })
            .collect(),
        overwrites,
        roles: commands.roles,
        members,
    }
}

fn server_app(app: backcord_discord::server_settings::ServerApp) -> ServerApp {
    ServerApp {
        id: app.id,
        application: app.application,
        name: app.name,
        icon: app.icon,
        added_by: app.added_by,
        added_ms: app.added_ms,
        scopes: app.scopes,
        permissions: app.permissions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prunes_first_count_goes_at_once_and_those_right_after_wait() {
        let mut counts = PruneCounts::default();
        let began = Instant::now();
        let after = |ms: u64| began + Duration::from_millis(ms);
        assert_eq!(counts.next(after(0)), (1, false), "as the dialog opens");
        // Ticked one after another: each waits, and only the newest is
        // still the last one once it did.
        assert_eq!(counts.next(after(200)), (2, true));
        assert_eq!(counts.next(after(400)), (3, true));
        assert_eq!(counts.asked, 3);
        assert_eq!(counts.next(after(400) + SEARCH_PAUSE), (4, false));
    }

    #[test]
    fn a_name_in_the_list_is_any_of_a_members_names() {
        let mut member = FoundMember::default();
        member.user.username = "elise.m".into();
        member.user.global_name = Some("Élise".into());
        member.nick = Some("Moderator".into());
        for name in ["Elise.M", "élise", "moderator"] {
            assert!(goes_by(&member, name), "{name}");
        }
        assert!(!goes_by(&member, "elise"), "only a whole name");
        assert!(!goes_by(&member, "mod"));
    }

    #[test]
    fn a_listed_nickname_that_draws_nothing_gives_way_to_their_name() {
        let mut member = FoundMember::default();
        member.user.username = "ann".into();
        member.nick = Some("\u{3164}".into());
        assert_eq!(listed(member, 0).person.name, "ann");
    }

    #[test]
    fn filters_go_in_discords_queries() {
        let body = search_body(&MembersQuery {
            filter: Box::new(crate::chat::MembersFilter {
                roles: vec!["30".into()],
                joined_since: Some(1_700_000_000_000),
                created_since: Some(1_420_070_400_000 + 1),
                join_methods: vec![5, 6],
                signals: vec![MemberSignal::TimedOut, MemberSignal::Spammer],
                now: 1_800_000_000_000,
            }),
            ..Default::default()
        });
        assert_eq!(
            body,
            json!({
                "or_query": {"safety_signals": {
                    "communication_disabled_until": {"range": {"gte": 1_800_000_000_000_u64}},
                    "unusual_account_activity": true,
                }},
                "and_query": {
                    "role_ids": {"and_query": ["30"]},
                    "guild_joined_at": {"range": {"gte": 1_700_000_000_000_u64}},
                    "user_id": {"range": {"gte": "4194304"}},
                    "join_source_type": {"or_query": [5, 6]},
                },
                "limit": 250,
            })
        );
    }

    #[test]
    fn a_search_sends_names_and_ids_as_discords_client_does() {
        let query = |text: &str| MembersQuery {
            text: text.into(),
            ..Default::default()
        };
        assert_eq!(
            search_body(&query("")),
            json!({"or_query": {}, "and_query": {}, "limit": 250})
        );
        assert_eq!(
            search_body(&query(" a ")),
            search_body(&query("")),
            "one character"
        );
        let body = search_body(&MembersQuery {
            text: "mal, 1400000000000000901,".into(),
            sort: 2,
            after: Some((1_700_000_000_000, "5".into())),
            limit: 500,
            ..Default::default()
        });
        assert_eq!(
            body,
            json!({
                "or_query": {},
                "and_query": {
                    "usernames": {"or_query": ["mal"]},
                    "user_id": {"or_query": ["1400000000000000901"]},
                },
                "limit": 500,
                "sort": 2,
                "after": {"guild_joined_at": 1_700_000_000_000u64, "user_id": "5"},
            })
        );
    }
}
