//! The gateway's message events for BACKCORD's own listeners beside the
//! window: the IRC bridge and the folder mirror (`mr4` plug-ins). Each
//! listener gets its own copy of what came; with none listening nothing is
//! copied, so this costs nothing while they're off.

use std::sync::{Arc, OnceLock};

use serde_json::Value;
use tokio::sync::broadcast;

/// A gateway event as it came: its name, as `MESSAGE_CREATE`, and data.
#[derive(Clone, Debug)]
pub struct FeedEvent {
    pub name: &'static str,
    pub data: Arc<Value>,
}

/// The events handed on; READY and the rest stay with the session.
pub const WANTED: [&str; 7] = [
    "MESSAGE_CREATE",
    "MESSAGE_UPDATE",
    "MESSAGE_DELETE",
    "THREAD_CREATE",
    "CHANNEL_CREATE",
    "CHANNEL_UPDATE",
    "CHANNEL_DELETE",
];

/// How many events a slow listener may fall behind before it skips some.
const BACKLOG: usize = 512;

fn sender() -> &'static broadcast::Sender<FeedEvent> {
    static SENDER: OnceLock<broadcast::Sender<FeedEvent>> = OnceLock::new();
    SENDER.get_or_init(|| broadcast::channel(BACKLOG).0)
}

/// A new listener, which hears what comes from now on.
pub fn subscribe() -> broadcast::Receiver<FeedEvent> {
    sender().subscribe()
}

/// Whether `name` is one the listeners hear, by its place in [`WANTED`].
fn wanted(name: &str) -> Option<&'static str> {
    WANTED.iter().find(|wanted| **wanted == name).copied()
}

/// A gateway event, for the listeners if there are any.
pub fn push(name: &str, data: &Value) {
    let sender = sender();
    if sender.receiver_count() == 0 {
        return;
    }
    if let Some(name) = wanted(name) {
        let _ = sender.send(FeedEvent {
            name,
            data: Arc::new(data.clone()),
        });
    }
}

/// An event as if the gateway had sent it, for tests of the listeners.
pub fn inject(name: &'static str, data: Value) {
    let _ = sender().send(FeedEvent {
        name,
        data: Arc::new(data),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listeners_hear_message_events_only() {
        let mut heard = subscribe();
        push("READY", &serde_json::json!({"big": true}));
        push("MESSAGE_CREATE", &serde_json::json!({"id": "1"}));
        let event = heard.try_recv().expect("one event");
        assert_eq!(event.name, "MESSAGE_CREATE");
        assert_eq!(event.data["id"], "1");
        assert!(heard.try_recv().is_err());
    }
}
