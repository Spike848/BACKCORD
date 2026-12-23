//! Custom plug-ins' view of Discord: each gateway event as it came, handed
//! to the hook BACKCORD's plug-in host sets while a plug-in listens.

use std::sync::{
    Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};

/// What hears each gateway event: its name, as `MESSAGE_CREATE`, and data.
pub type Hook = Box<dyn Fn(&str, &serde_json::Value) + Send + Sync>;

static HOOK: RwLock<Option<Hook>> = RwLock::new(None);
static ON: AtomicBool = AtomicBool::new(false);
static ME: Mutex<String> = Mutex::new(String::new());

/// Sets what hears the gateway's events, or none.
pub fn set(hook: Option<Hook>) {
    ON.store(hook.is_some(), Ordering::Relaxed);
    *HOOK
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = hook;
}

/// A gateway event, for the hook if there is one.
pub fn push(name: &str, data: &serde_json::Value) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    if let Some(hook) = HOOK
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
    {
        hook(name, data);
    }
}

/// Whether `key` of an event's data names what signs in as this account, or
/// joins its calls and streams as it: Discord sends those over the same
/// connection, and no plug-in's permission is for them.
fn signs_in(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("token")
        || key.contains("password")
        || key.contains("secret")
        || key.contains("session_id")
        || key == "ticket"
        || key == "backup_codes"
        // Family Center's links, which no permission is for either.
        || key == "linked_users"
}

/// `data` as a plug-in gets it: without this account's tokens and session
/// ids, at any depth.
pub fn for_plugins(data: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match data {
        Value::Object(keys) => Value::Object(
            keys.iter()
                .filter(|(key, _)| !signs_in(key))
                .map(|(key, value)| (key.clone(), for_plugins(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(for_plugins).collect()),
        other => other.clone(),
    }
}

/// Notes this account's user id, as the session knows it.
pub fn set_me(me: &str) {
    let mut kept = ME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *kept != me {
        me.clone_into(&mut kept);
    }
}

/// This account's user id; empty before it connected.
pub fn me() -> String {
    ME.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_plugin_gets_no_token_or_session() {
        let voice = json!({
            "token": "T", "guild_id": "1", "endpoint": "x.discord.media",
            "sessions": [{ "session_id": "S", "status": "online" }],
            "connected_accounts": [{ "id": "2", "access_token": "A" }],
            "content": "my token",
            "linked_users": [{ "user_id": "3" }],
        });
        assert_eq!(
            for_plugins(&voice),
            json!({
                "guild_id": "1", "endpoint": "x.discord.media",
                "sessions": [{ "status": "online" }],
                "connected_accounts": [{ "id": "2" }],
                "content": "my token",
            })
        );
    }
}
