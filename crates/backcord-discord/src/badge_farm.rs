//! BadgeFarmer, ported from aboveproof's plug-in for Equicord and Vencord
//! (https://github.com/aboveproof/BadgeFarmer, GPL-3.0): what it tells
//! Discord so the Game Time and Game Variety badges count. A game shows as
//! played on the profile (the activity, as game detection's would), and
//! the desktop client's game telemetry goes to `POST /science`: a
//! `launch_game` and `running_game_heartbeat`s with the time played,
//! each with an executable fingerprint made for this account and game,
//! as BadgeFarmer makes one when the client saw none.
//!
//! What is sent when is the core's (`backcord_core::discord_text::badge_farm`);
//! here are the game list, the events and the requests.

use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

/// A game Discord detects on Windows: its application id, name and the
/// executable its detection knows it by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FarmGame {
    pub id: String,
    pub name: String,
    pub exe: String,
}

/// One of the desktop client's game events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScienceEvent {
    /// The game started, at `at_ms`.
    Launch { game: FarmGame, at_ms: u64 },
    /// It ran `duration_ms` more in its session, told at `at_ms`: the
    /// first heartbeat of a session (`initial`) or its last.
    Heartbeat {
        game: FarmGame,
        session: String,
        duration_ms: u64,
        initial: bool,
        last: bool,
        at_ms: u64,
    },
}

/// Whether BadgeFarmer is on: Hardening's request firewall then lets its
/// `/science` requests through, as NoTrack's Allow Badge Tracking does.
static BADGE_TRACKING: AtomicBool = AtomicBool::new(false);

/// BadgeFarmer turned on or off.
pub fn allow_badge_tracking(on: bool) {
    BADGE_TRACKING.store(on, Ordering::Relaxed);
}

/// Whether `url` is a `/science` request BadgeFarmer may send.
pub(crate) fn tracking_allowed(url: &str) -> bool {
    BADGE_TRACKING.load(Ordering::Relaxed)
        && url::Url::parse(url).is_ok_and(|url| {
            let path = url.path();
            path.starts_with("/api/v") && path.ends_with("/science")
        })
}

/// The game BadgeFarmer shows as played, as the activity game detection
/// would make for it.
static SHOWN: LazyLock<watch::Sender<Option<Arc<Value>>>> =
    LazyLock::new(|| watch::channel(None).0);

/// Shows `game` as played since `started_ms`, or none.
pub fn show(game: Option<&FarmGame>, started_ms: u64) {
    SHOWN.send_replace(game.map(|game| {
        Arc::new(json!({
            "type": 0,
            "name": game.name,
            "application_id": game.id,
            "timestamps": {"start": started_ms},
        }))
    }));
}

pub(crate) fn shown() -> watch::Receiver<Option<Arc<Value>>> {
    SHOWN.subscribe()
}

/// The events' running number, as the client counts them.
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// The analytics token `/science` takes, by account, and when it came.
pub(crate) static TOKEN: Mutex<Option<(String, String, std::time::Instant)>> = Mutex::new(None);
/// How long a token is used before it's asked for again.
pub(crate) const TOKEN_AGE: std::time::Duration = std::time::Duration::from_secs(12 * 60 * 60);

/// The Windows games of Discord's list, once read this run.
pub(crate) static GAMES: Mutex<Option<Arc<Vec<FarmGame>>>> = Mutex::new(None);

/// A random id as Discord's client makes them, a UUID v4.
pub fn new_id() -> String {
    let bytes: [u8; 16] = rand::random();
    let mut bytes = bytes;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let hex: String = bytes
        .iter()
        .flat_map(|byte| {
            [byte >> 4, byte & 0x0f].map(|digit| char::from(DIGITS[usize::from(digit)]))
        })
        .collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// The executable fingerprint the client would send for `game`, as
/// BadgeFarmer makes one: 146 bytes of a PE header's size, build time and
/// hashes, the same for this account and game every time, masked with the
/// account's own key.
pub fn fingerprint(user: &str, game: &FarmGame) -> String {
    let sha = |text: String| -> [u8; 32] { Sha256::digest(text.as_bytes()).into() };
    let seed = format!("{}:{}:{user}", game.id, game.exe.to_lowercase());
    let header = sha(format!("pe_header_{seed}"));
    let guid = sha(format!("pe_guid_{seed}"));
    let section = sha(format!("pe_section_{seed}"));
    let cert = sha(format!("pe_cert_{seed}"));
    let mask = sha(format!("{user}https://discord.com/careers"));
    let mut bytes = [0u8; 146];
    let size = ((u32::from(header[0]) << 16) | (u32::from(header[1]) << 8) | u32::from(header[2]))
        + 8_388_608;
    let built = 1_735_689_600u32
        + ((u32::from(guid[0]) << 16) | (u32::from(guid[1]) << 8) | u32::from(guid[2]));
    bytes[0] = 1;
    bytes[1] = 3;
    bytes[2..10].copy_from_slice(&u64::from(size).to_le_bytes());
    bytes[10..14].copy_from_slice(&built.to_le_bytes());
    bytes[14..18].copy_from_slice(&size.to_le_bytes());
    bytes[18..50].copy_from_slice(&header);
    bytes[50..82].copy_from_slice(&guid);
    bytes[82..114].copy_from_slice(&section);
    bytes[114..146].copy_from_slice(&cert);
    for (index, byte) in bytes.iter_mut().enumerate().skip(1) {
        *byte ^= mask[(index - 1) & 31];
    }
    STANDARD.encode(bytes)
}

/// The events as `/science` takes them, from the client's `properties`
/// (its heartbeat session and launch signature), for `user` whose status
/// is `status`.
pub(crate) fn events(
    user: &str,
    status: &str,
    properties: &Value,
    sent: &[ScienceEvent],
) -> Vec<Value> {
    let text = |key: &str| properties[key].as_str().unwrap_or_default().to_owned();
    let session = text("client_heartbeat_session_id");
    let signature = text("launch_signature");
    let locale = properties["system_locale"].as_str().unwrap_or("en-US");
    sent.iter()
        .map(|event| {
            let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
            match event {
                ScienceEvent::Launch { game, at_ms } => json!({
                    "type": "launch_game",
                    "properties": {
                        "client_track_timestamp": at_ms,
                        "client_heartbeat_session_id": session,
                        "event_sequence_number": sequence,
                        "game": game.name,
                        "game_id": game.id,
                        "verified": true,
                        "elevated": false,
                        "is_launcher": false,
                        "game_platform": "desktop",
                        "detection_method": "verified_game",
                        "is_overlay_enabled": false,
                        "is_overlay_game_enabled": true,
                        "is_overlay_game_source": "OOP_DEFAULT_DATABASE",
                        "fullscreen_type": "UNKNOWN",
                        "hardware_display_count": 1,
                        "overlay_method": "Disabled",
                        "activity_status_enabled": true,
                        "activity_status_shared_guilds": [],
                        "current_user_status": status,
                        "game_detection_enabled": true,
                        "executable_path": game.exe,
                        "executable_fingerprint": fingerprint(user, game),
                        "voice_channel_id": null,
                        "voice_channel_type": null,
                        "voice_channel_bitrate": null,
                        "voice_channel_guild_id": null,
                        "hidden_by_distributor": false,
                        "game_metadata": null,
                        "client_performance_cpu": null,
                        "client_performance_memory": null,
                        "cpu_core_count": null,
                        "accessibility_features": 0,
                        "rendered_locale": locale,
                        "launch_signature": signature,
                        "client_rtc_state": null,
                        "client_app_state": "focused",
                        "client_send_timestamp": at_ms,
                    },
                }),
                ScienceEvent::Heartbeat {
                    game,
                    session: game_session,
                    duration_ms,
                    initial,
                    last,
                    at_ms,
                } => json!({
                    "type": "running_game_heartbeat",
                    "properties": {
                        "client_track_timestamp": at_ms,
                        "client_heartbeat_session_id": session,
                        "event_sequence_number": sequence,
                        "game_id": game.id,
                        "game_name": game.name,
                        "game_metadata": null,
                        "game_executable": game.exe,
                        "game_detection_enabled": true,
                        "initial_heartbeat": initial,
                        "final_heartbeat": last,
                        "game_session_id": game_session,
                        "duration_tracked_ms": duration_ms,
                        "rtc_connection_id": null,
                        "media_session_id": null,
                        "launch_signature": signature,
                        "client_app_state": "focused",
                        "client_send_timestamp": at_ms,
                    },
                }),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> FarmGame {
        FarmGame {
            id: "356875570916753438".into(),
            name: "Minecraft".into(),
            exe: "minecraft.exe".into(),
        }
    }

    #[test]
    fn a_fingerprint_is_the_same_for_an_account_and_game_and_differs_between_accounts() {
        let one = fingerprint("10", &game());
        assert_eq!(one, fingerprint("10", &game()));
        assert_ne!(one, fingerprint("11", &game()));
        let bytes = STANDARD.decode(&one).unwrap();
        assert_eq!(bytes.len(), 146);
        assert_eq!(bytes[0], 1, "its version stays unmasked");
    }

    #[test]
    fn events_carry_the_session_and_count_up() {
        let properties = json!({"client_heartbeat_session_id": "hb", "launch_signature": "sig"});
        let sent = events(
            "10",
            "online",
            &properties,
            &[
                ScienceEvent::Launch {
                    game: game(),
                    at_ms: 5,
                },
                ScienceEvent::Heartbeat {
                    game: game(),
                    session: "s".into(),
                    duration_ms: 60_000,
                    initial: false,
                    last: true,
                    at_ms: 65_000,
                },
            ],
        );
        assert_eq!(sent[0]["type"], "launch_game");
        assert_eq!(sent[0]["properties"]["game_id"], "356875570916753438");
        assert_eq!(sent[1]["properties"]["duration_tracked_ms"], 60_000);
        assert_eq!(sent[1]["properties"]["final_heartbeat"], true);
        assert_eq!(sent[1]["properties"]["client_heartbeat_session_id"], "hb");
        let (a, b) = (
            sent[0]["properties"]["event_sequence_number"]
                .as_u64()
                .unwrap(),
            sent[1]["properties"]["event_sequence_number"]
                .as_u64()
                .unwrap(),
        );
        assert!(b > a);
    }

    #[test]
    fn the_firewall_lets_only_science_through_while_on() {
        allow_badge_tracking(false);
        assert!(!tracking_allowed("https://discord.com/api/v9/science"));
        allow_badge_tracking(true);
        assert!(tracking_allowed("https://discord.com/api/v9/science"));
        assert!(!tracking_allowed("https://discord.com/api/v9/users/@me"));
        allow_badge_tracking(false);
    }

    #[test]
    fn ids_are_uuids() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
    }
}
