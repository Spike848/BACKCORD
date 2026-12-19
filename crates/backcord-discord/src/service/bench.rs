//! Times the tracker's hot paths on a large account: READY, the snapshot
//! the publisher takes up to 60 times a second, and bursts of the busiest
//! gateway events with snapshots between them, as a live session meets
//! them. The events go through [`Tracker::apply`] as the session hands them
//! over, already parsed from JSON; the network, the member lists' own
//! bookkeeping and the window are left out.
//!
//! Ignored, as a measurement: `scripts/bench-discord` runs it with the
//! `fast` profile and prints its table; see docs/measurements/README.md.
//!
//! The account: 50 servers of 40 channels each, 5,000 members learned (100
//! a server), 500 friends with presences, 20 blocked, 20 friend requests,
//! 100 DMs and 10 group DMs, 200 people in voice channels, and 10 folders.
//! The first server's first text channel is open.
//!
//! The test binary counts allocations with a global allocator of its own,
//! which only adds an atomic count to each; [`counted`] reads it.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{Snapshot, tracker::Tracker};
use crate::{event::Event, message::Names, ready::permission, settings::Folder};

struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call goes straight to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size() as u64, Relaxed);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        BYTES.fetch_add(size as u64, Relaxed);
        // SAFETY: the caller keeps GlobalAlloc's contract, which this passes on.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The allocations made and bytes asked for so far.
fn counted() -> (u64, u64) {
    (ALLOCATIONS.load(Relaxed), BYTES.load(Relaxed))
}

const SERVERS: u64 = 50;
const MEMBERS_PER_SERVER: u64 = 100;
const FRIENDS: u64 = 500;
const DMS: u64 = 100;
const IN_VOICE_PER_SERVER: u64 = 4;
const TEXT_CHANNELS: u64 = 28;
const VOICE_CHANNELS: u64 = 8;
const CATEGORIES: u64 = 4;
const ROLES: u64 = 15;

/// Snapshots go out about once a frame (`publisher::PUBLISH_GAP`, 16 ms);
/// a burst of a few thousand events a second gives one every this many.
const EVENTS_PER_SNAPSHOT: usize = 64;

/// A snowflake-like id, numbered.
fn id(n: u64) -> String {
    (1_100_000_000_000_000_000 + n * 4_194_304).to_string()
}

fn me() -> String {
    id(999_999)
}

fn user(n: u64) -> String {
    id(1_000_000 + n)
}

fn guild(g: u64) -> String {
    id(10_000 + g * 1_000)
}

/// The `k`th channel or role of server `g`.
fn in_guild(g: u64, k: u64) -> String {
    id(10_000 + g * 1_000 + k)
}

fn text_channel(g: u64, k: u64) -> String {
    in_guild(g, 100 + k)
}

fn voice_channel(g: u64, k: u64) -> String {
    in_guild(g, 200 + k)
}

fn role(g: u64, k: u64) -> String {
    in_guild(g, 1 + k)
}

/// The `n`th friend's user number: friends are spread over the servers.
fn friend(n: u64) -> u64 {
    n * 10
}

fn user_object(n: u64) -> Value {
    json!({
        "id": user(n), "username": format!("user{n}"), "global_name": format!("User {n}"),
        "avatar": "0123456789abcdef0123456789abcdef", "discriminator": "0",
    })
}

/// Member `m` of server `g` as READY lists it, with the nickname a third
/// of them have.
fn member(g: u64, m: u64) -> Value {
    let n = g * MEMBERS_PER_SERVER + m;
    json!({
        "user_id": user(n), "roles": [role(g, 1 + n % (ROLES - 1))],
        "nick": n.is_multiple_of(3).then(|| format!("Nick {n}")),
        "joined_at": "2025-01-01T00:00:00.000000+00:00", "flags": 0, "pending": false,
    })
}

fn activities(game: u64) -> Value {
    json!([
        {"type": 4, "name": "Custom Status", "state": "around", "id": "custom"},
        {"type": 0, "name": format!("Game {game}"), "application_id": id(7_000_000 + game),
         "created_at": 1_790_000_000_000_u64, "timestamps": {"start": 1_790_000_000_000_u64}},
    ])
}

const STATUSES: [&str; 3] = ["online", "idle", "dnd"];

fn server(g: u64) -> Value {
    let everyone = (permission::VIEW_CHANNEL
        | permission::SEND_MESSAGES
        | permission::CONNECT
        | permission::SPEAK)
        .to_string();
    let mut channels = Vec::new();
    for k in 0..CATEGORIES {
        channels.push(json!({
            "id": in_guild(g, 50 + k), "type": 4, "name": format!("Group {k}"), "position": k,
            "permission_overwrites": [],
        }));
    }
    for k in 0..TEXT_CHANNELS {
        channels.push(json!({
            "id": text_channel(g, k), "type": 0, "name": format!("channel-{k}"), "position": k,
            "parent_id": in_guild(g, 50 + k % CATEGORIES), "topic": format!("What channel {k} is for"),
            "last_message_id": id(5_000_000 + g * 100 + k),
            "permission_overwrites": [
                {"id": role(g, 1 + k % (ROLES - 1)), "type": 0, "allow": "2048", "deny": "0"},
            ],
        }));
    }
    for k in 0..VOICE_CHANNELS {
        channels.push(json!({
            "id": voice_channel(g, k), "type": 2, "name": format!("Voice {k}"), "position": k,
            "parent_id": in_guild(g, 50 + CATEGORIES - 1), "bitrate": 64000, "user_limit": 0,
            "permission_overwrites": [],
        }));
    }
    let roles: Vec<Value> = (0..ROLES)
        .map(|k| {
            json!({
                "id": if k == 0 { guild(g) } else { role(g, k) }, "name": format!("Role {k}"),
                "permissions": if k == 0 { everyone.clone() } else { "0".to_owned() },
                "position": k, "color": k * 0x0101, "hoist": k % 4 == 0, "managed": false,
                "mentionable": false, "flags": 0,
            })
        })
        .collect();
    json!({
        "id": guild(g),
        "properties": {"id": guild(g), "name": format!("Server {g}"), "owner_id": user(g * MEMBERS_PER_SERVER)},
        "channels": channels, "threads": [], "roles": roles, "emojis": [], "stickers": [],
        "member_count": 1_000 + g, "joined_at": "2025-01-01T00:00:00.000000+00:00",
    })
}

/// The account's READY.
fn ready() -> Value {
    let users: Vec<Value> = (0..SERVERS * MEMBERS_PER_SERVER).map(user_object).collect();
    let merged: Vec<Value> = (0..SERVERS)
        .map(|g| {
            let mut members: Vec<Value> = (0..MEMBERS_PER_SERVER).map(|m| member(g, m)).collect();
            members.push(
                json!({"user_id": me(), "roles": [], "joined_at": "2025-01-01T00:00:00.000000+00:00"}),
            );
            Value::Array(members)
        })
        .collect();
    let mut relationships: Vec<Value> = (0..FRIENDS)
        .map(|f| {
            json!({"id": user(friend(f)), "user_id": user(friend(f)), "type": 1, "nickname": null,
                   "since": "2024-06-01T00:00:00.000000+00:00"})
        })
        .collect();
    for n in 0..20 {
        relationships.push(json!({"id": user(friend(n) + 1), "type": 2}));
        relationships.push(json!({"id": user(friend(n) + 2), "type": 3,
                                  "since": "2026-12-01T00:00:00.000000+00:00"}));
    }
    let mut private: Vec<Value> = (0..DMS)
        .map(|n| {
            json!({"id": id(2_000_000 + n), "type": 1, "recipient_ids": [user(friend(n))],
                   "last_message_id": id(3_000_000 + n)})
        })
        .collect();
    for n in 0..10 {
        private.push(json!({
            "id": id(2_100_000 + n), "type": 3, "name": format!("Group {n}"), "owner_id": me(),
            "recipient_ids": (0..4).map(|k| user(friend(n * 4 + k))).collect::<Vec<_>>(),
            "last_message_id": id(3_100_000 + n),
        }));
    }
    json!({
        "v": 9, "session_id": "bench",
        "user": {"id": me(), "username": "me", "global_name": "Me", "premium_type": 2,
                 "mfa_enabled": true, "email": "me@example.invalid", "verified": true},
        "users": users,
        "guilds": (0..SERVERS).map(server).collect::<Vec<_>>(),
        "merged_members": merged,
        "relationships": relationships,
        "private_channels": private,
        "sessions": [],
    })
}

/// READY_SUPPLEMENTAL: the friends' presences, some of each server's, and
/// who is in voice.
fn supplemental() -> Value {
    let friends: Vec<Value> = (0..FRIENDS)
        .map(|f| {
            let status = STATUSES[(f % 3) as usize];
            json!({"user_id": user(friend(f)), "status": status, "client_status": {"desktop": status},
                   "activities": activities(f % 20)})
        })
        .collect();
    let guild_presences: Vec<Value> = (0..SERVERS)
        .map(|g| {
            (0..20)
                .map(|m| {
                    json!({"user_id": user(g * MEMBERS_PER_SERVER + m * 5), "status": "online",
                           "client_status": {"web": "online"}, "activities": []})
                })
                .collect()
        })
        .collect();
    let guilds: Vec<Value> = (0..SERVERS)
        .map(|g| {
            let states: Vec<Value> = (0..IN_VOICE_PER_SERVER)
                .map(|k| voice_state(g, 50 + k, Some(k % VOICE_CHANNELS), k % 2 == 0))
                .collect();
            json!({"id": guild(g), "voice_states": states, "activity_instances": []})
        })
        .collect();
    json!({
        "merged_presences": {"friends": friends, "guilds": guild_presences},
        "merged_members": (0..SERVERS).map(|_| json!([])).collect::<Vec<_>>(),
        "guilds": guilds,
        "lazy_private_channels": [],
    })
}

/// Member `m` of server `g` in voice channel `channel`, or out of voice.
fn voice_state(g: u64, m: u64, channel: Option<u64>, muted: bool) -> Value {
    let n = g * MEMBERS_PER_SERVER + m;
    let mut member = member(g, m);
    member["user"] = user_object(n);
    json!({
        "guild_id": guild(g), "user_id": user(n), "session_id": format!("s{n}"),
        "channel_id": channel.map(|k| voice_channel(g, k)), "self_mute": muted, "self_deaf": false,
        "mute": false, "deaf": false, "self_video": false, "suppress": false, "member": member,
    })
}

/// The server list: ten folders of three servers, then the rest alone.
fn server_list() -> Vec<Folder> {
    let mut list: Vec<Folder> = (0..10)
        .map(|n| Folder {
            id: (900 + n).to_string(),
            name: Some(format!("Folder {n}")),
            color: Some(0x5865f2),
            servers: (0..3).map(|k| guild(n * 3 + k)).collect(),
        })
        .collect();
    list.extend((30..SERVERS).map(|g| Folder {
        id: String::new(),
        name: None,
        color: None,
        servers: vec![guild(g)],
    }));
    list
}

/// The open channel's server, whose own member changes alone should render
/// its messages again.
const OPEN: u64 = 0;

/// What the open channel compares to tell whether the names its messages
/// show changed (`OpenChannel::names_changed` in backcord-core).
fn open_channel_version(names: &Names) -> u64 {
    names.version_in(&guild(OPEN))
}

/// The account after READY and READY_SUPPLEMENTAL, with its server list set
/// and a channel open, and the names it shares with its snapshots.
fn account(ready: &Value, supplemental: &Value) -> (Tracker, Arc<RwLock<Names>>) {
    let names = Arc::new(RwLock::new(Names::default()));
    let mut tracker = Tracker::from_ready(me(), ready, names.clone());
    tracker.apply(&Event::ReadySupplemental, supplemental);
    tracker.set_server_list(&server_list());
    tracker.view(&guild(OPEN), Some(&text_channel(OPEN, 0)));
    (tracker, names)
}

/// One round of a case: its time in all, the part the snapshots took, the
/// snapshots taken, the times the open channel would render its messages
/// again, and the allocations made and bytes asked for.
#[derive(Clone, Copy, Default)]
struct Round {
    total: Duration,
    snapshots_took: Duration,
    snapshots: u64,
    renders: u64,
    allocations: u64,
    bytes: u64,
}

/// Applies `events` to a fresh account in order, taking a snapshot after
/// every `every` events if any of them changed it, and keeping the last
/// as the publisher's channel does.
fn burst(ready: &Value, supplemental: &Value, events: &[(Event, Value)], every: usize) -> Round {
    let (mut tracker, names) = account(ready, supplemental);
    let mut published = Arc::new(tracker.snapshot());
    let read = |names: &RwLock<Names>| open_channel_version(&names.read().unwrap());
    let mut rendered = read(&names);
    let mut round = Round::default();
    let (allocations, bytes) = counted();
    let start = Instant::now();
    let mut stale = false;
    for (at, (event, data)) in events.iter().enumerate() {
        stale |= tracker.apply(event, data);
        if (at + 1) % every == 0 || at + 1 == events.len() {
            // The open channel checks its names as each frame draws.
            let version = read(&names);
            if version != rendered {
                rendered = version;
                round.renders += 1;
            }
            if stale {
                let took = Instant::now();
                published = Arc::new(tracker.snapshot());
                round.snapshots_took += took.elapsed();
                round.snapshots += 1;
                stale = false;
            }
        }
    }
    round.total = start.elapsed();
    let (now, now_bytes) = counted();
    round.allocations = now - allocations;
    round.bytes = now_bytes - bytes;
    black_box(published);
    round
}

/// The middle of each field of `rounds`, apart.
fn median(rounds: &[Round]) -> Round {
    fn mid<T: Ord + Copy>(mut values: Vec<T>) -> T {
        values.sort_unstable();
        values[values.len() / 2]
    }
    Round {
        total: mid(rounds.iter().map(|round| round.total).collect()),
        snapshots_took: mid(rounds.iter().map(|round| round.snapshots_took).collect()),
        snapshots: mid(rounds.iter().map(|round| round.snapshots).collect()),
        renders: mid(rounds.iter().map(|round| round.renders).collect()),
        allocations: mid(rounds.iter().map(|round| round.allocations).collect()),
        bytes: mid(rounds.iter().map(|round| round.bytes).collect()),
    }
}

/// How many rounds each case runs: `BENCH_ROUNDS`, or 7.
fn rounds() -> usize {
    std::env::var("BENCH_ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(7)
        .max(1)
}

fn micros(duration: Duration, per: u64) -> String {
    format!("{:.2}", duration.as_secs_f64() * 1e6 / per.max(1) as f64)
}

/// A row of the table: `ops` operations of `name`, per operation.
fn row(name: &str, ops: u64, round: &Round) {
    let snapshot = if round.snapshots == 0 {
        "-".to_owned()
    } else {
        micros(round.snapshots_took, round.snapshots)
    };
    println!(
        "| {name} | {ops} | {:.2} | {} | {} | {} | {snapshot} | {} | {:.0} | {:.1} |",
        round.total.as_secs_f64() * 1e3,
        micros(round.total, ops),
        micros(round.total.saturating_sub(round.snapshots_took), ops),
        round.snapshots,
        round.renders,
        round.allocations as f64 / ops.max(1) as f64,
        round.bytes as f64 / 1024.0 / ops.max(1) as f64,
    );
}

/// `count` PRESENCE_UPDATEs: three in ten a friend's, the rest server
/// members' with their server, as Discord sends them for each server
/// subscribed to.
fn presences(count: u64) -> Vec<(Event, Value)> {
    (0..count)
        .map(|i| {
            let status = STATUSES[((i / 7) % 3) as usize];
            let (n, guild_id) = if i % 10 < 3 {
                (friend((i * 37) % FRIENDS), None)
            } else {
                let g = (i * 7) % SERVERS;
                (
                    g * MEMBERS_PER_SERVER + (i * 13) % MEMBERS_PER_SERVER,
                    Some(guild(g)),
                )
            };
            let mut data = json!({
                "user": {"id": user(n)}, "status": status, "client_status": {"desktop": status},
                "activities": activities((i / 3) % 20),
            });
            if let Some(guild_id) = guild_id {
                data["guild_id"] = json!(guild_id);
            }
            (Event::PresenceUpdate, data)
        })
        .collect()
}

/// `count` GUILD_MEMBER_UPDATEs, each a new nickname, in servers other
/// than the open channel's.
fn member_updates(count: u64) -> Vec<(Event, Value)> {
    (0..count)
        .map(|i| {
            let g = 1 + i % (SERVERS - 1);
            let m = (i * 13) % MEMBERS_PER_SERVER;
            let mut data = member(g, m);
            data["guild_id"] = json!(guild(g));
            data["user"] = user_object(g * MEMBERS_PER_SERVER + m);
            data["nick"] = json!(format!("Renamed {i}"));
            (Event::GuildMemberUpdate, data)
        })
        .collect()
}

/// `count` member list SYNCs of 100 rows each, in servers other than the
/// open channel's: the members as they were, their presences changing.
fn member_list_syncs(count: u64) -> Vec<(Event, Value)> {
    (0..count)
        .map(|i| {
            let g = 1 + i % (SERVERS - 1);
            let status = STATUSES[((i / (SERVERS - 1)) % 3) as usize];
            let mut items = vec![json!({"group": {"id": "online", "count": MEMBERS_PER_SERVER}})];
            for m in 0..MEMBERS_PER_SERVER {
                let n = g * MEMBERS_PER_SERVER + m;
                let mut row = member(g, m);
                row["user"] = user_object(n);
                row["presence"] = json!({
                    "user": {"id": user(n)}, "status": status, "client_status": {"desktop": status},
                    "activities": [],
                });
                items.push(json!({ "member": row }));
            }
            let data = json!({
                "guild_id": guild(g), "id": "3216549870", "member_count": 1_000 + g,
                "online_count": 300, "groups": [{"id": "online", "count": MEMBERS_PER_SERVER}],
                "ops": [{"op": "SYNC", "range": [0, 99], "items": items}],
            });
            (Event::GuildMemberListUpdate, data)
        })
        .collect()
}

/// `count` VOICE_STATE_UPDATEs: people in voice moving between their
/// server's channels, and muting.
fn voice_moves(count: u64) -> Vec<(Event, Value)> {
    (0..count)
        .map(|i| {
            let g = i % SERVERS;
            let m = 50 + (i / SERVERS) % IN_VOICE_PER_SERVER;
            let data = voice_state(g, m, Some((i * 3) % VOICE_CHANNELS), i % 2 == 0);
            (Event::VoiceStateUpdate, data)
        })
        .collect()
}

#[test]
#[ignore = "a measurement: scripts/bench-discord runs it"]
fn tracker_hot_paths() {
    // Past the line libtest starts with the test's name.
    println!();
    let ready = ready();
    let supplemental = supplemental();
    let rounds = rounds();

    // What the account came to, so a change to the parsers that leaves it
    // smaller doesn't pass for a faster tracker.
    let (mut tracker, _names) = account(&ready, &supplemental);
    let snapshot: Snapshot = tracker.snapshot();
    let in_voice: usize = snapshot.voice.values().map(Vec::len).sum();
    println!(
        "account: {} servers, {} folders, {} friends, {} blocked, {} requests, {} DMs, {} in voice",
        snapshot.servers.len(),
        snapshot.folders.len(),
        snapshot.friend_list.len(),
        snapshot.blocked_list.len(),
        snapshot.friend_requests.len(),
        snapshot.conversations.len(),
        in_voice,
    );
    assert_eq!(snapshot.servers.len() as u64, SERVERS);
    assert_eq!(snapshot.friend_list.len() as u64, FRIENDS);
    assert_eq!(in_voice as u64, SERVERS * IN_VOICE_PER_SERVER);
    drop((tracker, snapshot));

    println!("rounds: {rounds}, a snapshot every {EVENTS_PER_SNAPSHOT} events in a burst");
    println!();
    println!(
        "| case | ops | total ms | µs/op | µs/op without snapshots | snapshots | µs/snapshot | open channel renders | allocations/op | KiB/op |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");

    // READY and READY_SUPPLEMENTAL into a tracker, and its first snapshot.
    let ready_rounds: Vec<Round> = (0..rounds)
        .map(|_| {
            let (allocations, bytes) = counted();
            let start = Instant::now();
            let (mut tracker, _names) = account(&ready, &supplemental);
            let took = Instant::now();
            black_box(tracker.snapshot());
            let snapshot = took.elapsed();
            let total = start.elapsed();
            let (now, now_bytes) = counted();
            Round {
                total,
                snapshots_took: snapshot,
                snapshots: 1,
                renders: 0,
                allocations: now - allocations,
                bytes: now_bytes - bytes,
            }
        })
        .collect();
    row(
        "READY + READY_SUPPLEMENTAL, first snapshot",
        1,
        &median(&ready_rounds),
    );

    // The snapshot alone, as the publisher takes one after a change that
    // touched nothing it lists (most events), 600 times: ten seconds' worth
    // at 60 a second.
    let idle: Vec<Round> = (0..rounds)
        .map(|_| {
            let (mut tracker, _names) = account(&ready, &supplemental);
            let mut published = Arc::new(tracker.snapshot());
            let (allocations, bytes) = counted();
            let start = Instant::now();
            for _ in 0..600 {
                published = Arc::new(tracker.snapshot());
            }
            let total = start.elapsed();
            let (now, now_bytes) = counted();
            black_box(published);
            Round {
                total,
                snapshots_took: total,
                snapshots: 600,
                renders: 0,
                allocations: now - allocations,
                bytes: now_bytes - bytes,
            }
        })
        .collect();
    row("snapshot, nothing changed", 600, &median(&idle));

    // A friend's presence changing, then a snapshot, 600 times: the lists
    // of people the snapshot carries change each time.
    let friend_presences: Vec<(Event, Value)> = presences(6_000)
        .into_iter()
        .filter(|(_, data)| data["guild_id"].is_null())
        .take(600)
        .collect();
    let friend_rounds: Vec<Round> = (0..rounds)
        .map(|_| burst(&ready, &supplemental, &friend_presences, 1))
        .collect();
    row(
        "friend PRESENCE_UPDATE + snapshot",
        friend_presences.len() as u64,
        &median(&friend_rounds),
    );

    // The bursts. A SYNC is a hundred rows, so one goes out after each.
    let cases: [(&str, Vec<(Event, Value)>); 4] = [
        ("PRESENCE_UPDATE burst", presences(10_000)),
        ("GUILD_MEMBER_UPDATE, other servers", member_updates(5_000)),
        (
            "member list SYNC of 100 rows, other servers",
            member_list_syncs(100),
        ),
        ("VOICE_STATE_UPDATE moves", voice_moves(2_000)),
    ];
    for (name, events) in &cases {
        let every = if events.len() <= 100 {
            1
        } else {
            EVENTS_PER_SNAPSHOT
        };
        let measured: Vec<Round> = (0..rounds)
            .map(|_| burst(&ready, &supplemental, events, every))
            .collect();
        row(name, events.len() as u64, &median(&measured));
    }
}
