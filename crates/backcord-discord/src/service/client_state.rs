//! What BACKCORD already has of the account, which IDENTIFY tells Discord
//! in its `client_state` so READY sends only what changed: each server's
//! `version`, kept with the server itself ([`crate::ready::Server::version`]),
//! the newest message known in their channels, and the versions of the read
//! states and notification settings, kept here with the unread state they
//! describe. See <https://docs.discord.food/gateway/gateway-events#client-state-structure>.
//!
//! The cache saves this beside the snapshot, in the same file at the same
//! time, so a version is never saved without what it describes. A cache
//! without it identifies with an empty `client_state` and gets everything.

use serde_json::{Map, Value, json};

use super::Snapshot;
use crate::unread::Unreads;

/// How much older than the newest message known the
/// `highest_last_message_id` sent is: Discord says which channels have
/// newer messages than it, and a margin covers messages of servers that
/// told BACKCORD of theirs late, in a passive update. A margin costs only a
/// few more channels listed.
const MARGIN_MS: u64 = 10 * 60 * 1000;

/// The versions of what READY sent besides servers, and the unread state
/// they describe.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ClientState {
    pub read_state_version: Option<u64>,
    pub user_guild_settings_version: Option<u64>,
    pub api_code_version: Option<u64>,
    pub unreads: Unreads,
}

impl ClientState {
    /// The versions READY gives, without unread state.
    pub(super) fn versions_from(ready: &Value) -> Self {
        Self {
            read_state_version: ready["read_state"]["version"].as_u64(),
            user_guild_settings_version: ready["user_guild_settings"]["version"].as_u64(),
            api_code_version: ready["api_code_version"].as_u64(),
            unreads: Unreads::default(),
        }
    }
}

/// IDENTIFY's `client_state`: what `snapshot`'s servers and `kept` hold.
/// Without `kept`, as from a cache saved before it was, nothing: each
/// server's channels' newest messages live there, which a partial server
/// doesn't send again.
pub(super) fn identify(snapshot: &Snapshot, kept: Option<&ClientState>) -> Value {
    let Some(kept) = kept else {
        return json!({"guild_versions": {}});
    };
    let mut versions = Map::new();
    let mut newest = 0;
    for server in &snapshot.servers {
        let Some(version) = server.version else {
            continue;
        };
        versions.insert(server.id.clone(), json!(version));
        let channels = server
            .text_channels
            .iter()
            .chain(&server.voice_channels)
            .chain(&server.threads)
            .map(|channel| channel.id.as_str());
        newest = newest.max(kept.unreads.newest_of(channels));
    }
    let mut state = json!({"guild_versions": versions});
    if !versions_empty(&state) {
        let highest = newest.saturating_sub(MARGIN_MS << 22);
        state["highest_last_message_id"] = json!(highest.to_string());
    }
    for (name, version) in [
        // Without which are a server's, all are asked for again.
        (
            "read_state_version",
            kept.read_state_version
                .filter(|_| kept.unreads.knows_servers()),
        ),
        (
            "user_guild_settings_version",
            kept.user_guild_settings_version,
        ),
        ("api_code_version", kept.api_code_version),
    ] {
        if let Some(version) = version {
            state[name] = json!(version);
        }
    }
    state
}

fn versions_empty(state: &Value) -> bool {
    state["guild_versions"]
        .as_object()
        .is_none_or(Map::is_empty)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{marked::MarkedServer, ready};

    fn ready_with(guilds: Value) -> Value {
        json!({
            "guilds": guilds,
            "read_state": {"entries": [{"id": "11", "last_message_id": "500"}], "partial": false, "version": 7},
            "user_guild_settings": {"entries": [], "partial": false, "version": 3},
            "api_code_version": 1,
        })
    }

    #[test]
    fn an_old_cache_identifies_with_nothing() {
        assert_eq!(
            identify(&Snapshot::default(), None),
            json!({"guild_versions": {}})
        );
    }

    #[test]
    fn identifies_with_each_servers_version_and_the_newest_message() {
        let guild = json!({"id": "10", "version": "42", "properties": {"name": "Server"},
            "channels": [{"id": "11", "type": 0, "name": "general", "last_message_id": (9_000u64 << 22).to_string()}]});
        let ready = ready_with(json!([guild, {"id": "20", "properties": {"name": "Old"}}]));
        let servers = ready::servers(&ready);
        assert_eq!(servers[0].version, Some(42));
        let mut kept = ClientState::versions_from(&ready);
        kept.unreads = Unreads::from_ready(&ready);
        let snapshot = Snapshot {
            servers: servers.into_iter().map(MarkedServer::from).collect(),
            ..Default::default()
        };
        let state = identify(&snapshot, Some(&kept));
        assert_eq!(
            state["guild_versions"],
            json!({"10": 42}),
            "one without a version is asked for whole"
        );
        // Ten minutes before the newest message, as a snowflake.
        let margin = MARGIN_MS << 22;
        assert_eq!(
            state["highest_last_message_id"],
            ((9_000u64 << 22).saturating_sub(margin)).to_string()
        );
        assert_eq!(state["read_state_version"], 7);
        assert_eq!(state["user_guild_settings_version"], 3);
        assert_eq!(state["api_code_version"], 1);
        // Read states kept before BACKCORD noted which are a server's.
        let mut old = serde_json::to_value(&kept).unwrap();
        old["unreads"].as_object_mut().unwrap().remove("in_servers");
        let old: ClientState = serde_json::from_value(old).unwrap();
        let state = identify(&snapshot, Some(&old));
        assert_eq!(state["read_state_version"], Value::Null);
        assert_eq!(state["user_guild_settings_version"], 3);
    }
}
