//! The game this account shares: the Custom Activity chosen, else what a
//! game says over Rich Presence, or else the game detection finds. The
//! account's `show_current_game` setting turns them on and off; the custom
//! status stays apart from them. The local RPC server runs either way, for
//! discord.com's links and games' invites: only what its games say waits
//! for sharing.

use crate::{api::Api, service::Snapshot};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::watch;

type Activity = Option<Arc<Value>>;

/// The Discord Activity open in BACKCORD's window, as it says it's played
/// (`SET_ACTIVITY`), shown as Rich Presence is.
static EMBEDDED: std::sync::LazyLock<watch::Sender<Activity>> =
    std::sync::LazyLock::new(|| watch::channel(None).0);

/// Shows the Activity open as the game played, or none once it closes.
pub fn set_embedded(activity: Option<Value>) {
    EMBEDDED.send_replace(activity.map(Arc::new));
}

/// Whether discord.com's pages may open their links here over the local
/// RPC server's WebSocket, as Settings' "Allow discord.com to open links
/// in BACKCORD" says: on unless turned off.
static DISCORD_PAGES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Lets discord.com's pages open their links here, or no longer; pages
/// already connected keep their connection.
pub fn allow_discord_pages(on: bool) {
    DISCORD_PAGES.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether discord.com's pages may open their links here.
pub fn discord_pages() -> bool {
    DISCORD_PAGES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The game the account shows it plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    pub name: String,
    /// When it started, in Unix milliseconds, when the game says.
    pub started_ms: Option<u64>,
}

impl Playing {
    /// The game an activity names, if it names one.
    pub(crate) fn of(activity: &Value) -> Option<Self> {
        let name = activity["name"].as_str()?.trim();
        (!name.is_empty()).then(|| Self {
            name: name.to_owned(),
            started_ms: activity
                .pointer("/timestamps/start")
                .and_then(Value::as_u64),
        })
    }
}

/// Runs the local RPC server, and detection while `shown` holds, and gives
/// the activity they make while it holds, until the receiver goes. `found`
/// hears the game detection alone finds running, which quests count: never
/// a Custom Activity or what a program says over Rich Presence.
pub(crate) fn start(
    api: Arc<Api>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    mut shown: watch::Receiver<bool>,
    bridge: Arc<crate::service::RpcBridge>,
    found: watch::Sender<Activity>,
) -> watch::Receiver<Activity> {
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = (snapshots, bridge);
    let (activity, receiver) = watch::channel(None);
    tokio::spawn(async move {
        #[cfg(any(target_os = "linux", windows))]
        let rpc = crate::rpc::start(api.clone(), snapshots, bridge);
        #[cfg(not(any(target_os = "linux", windows)))]
        let (_rpc, rpc) = watch::channel(None);
        loop {
            if *shown.borrow_and_update() {
                let detected = crate::game_detection::start(api.clone());
                let custom = crate::custom_activity::start(api.clone());
                let embedded = EMBEDDED.subscribe();
                tokio::select! {
                    () = combine(custom, embedded, rpc.clone(), detected, activity.clone(), &found) => return,
                    () = hidden(&mut shown) => {}
                }
                activity.send_replace(None);
                found.send_replace(None);
            } else {
                tokio::select! {
                    () = activity.closed() => return,
                    result = shown.changed() => if result.is_err() { return; },
                }
            }
        }
    });
    receiver
}

/// Waits for sharing to stop. Once the session is gone, the activity's
/// receiver goes with it, which ends [`combine`] instead.
async fn hidden(shown: &mut watch::Receiver<bool>) {
    while shown.changed().await.is_ok() {
        if !*shown.borrow_and_update() {
            return;
        }
    }
    std::future::pending::<()>().await;
}

async fn combine(
    mut custom: watch::Receiver<Activity>,
    mut embedded: watch::Receiver<Activity>,
    mut rpc: watch::Receiver<Activity>,
    mut detected: watch::Receiver<Activity>,
    shown: watch::Sender<Activity>,
    found: &watch::Sender<Activity>,
) {
    let mut custom_open = true;
    let mut embedded_open = true;
    let mut rpc_open = true;
    let mut detection_open = true;
    loop {
        let running = detection_open.then(|| detected.borrow().clone()).flatten();
        found.send_if_modified(|old| {
            let changed = *old != running;
            if changed {
                *old = running;
            }
            changed
        });
        let next = custom_open
            .then(|| custom.borrow().clone())
            .flatten()
            .or_else(|| embedded_open.then(|| embedded.borrow().clone()).flatten())
            .or_else(|| rpc_open.then(|| rpc.borrow().clone()).flatten())
            .or_else(|| detection_open.then(|| detected.borrow().clone()).flatten());
        shown.send_if_modified(|old| {
            if *old == next {
                false
            } else {
                *old = next;
                true
            }
        });
        tokio::select! {
            () = shown.closed() => return,
            result = custom.changed(), if custom_open => custom_open = result.is_ok(),
            result = embedded.changed(), if embedded_open => embedded_open = result.is_ok(),
            result = rpc.changed(), if rpc_open => rpc_open = result.is_ok(),
            result = detected.changed(), if detection_open => detection_open = result.is_ok(),
        }
    }
}

/// Puts what this session shows in `presence`, in the order Discord's client
/// sends it: the custom status, the game, then the music.
pub(crate) fn merge(presence: &mut Value, game: Option<&Value>, music: Option<&Value>) {
    if let Some(activities) = presence["activities"].as_array_mut() {
        activities.retain(|value| value["type"] == 4);
        activities.extend(game.cloned());
        activities.extend(music.cloned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn rpc_overrides_detection_and_disconnect_restores_it() {
        let (rpc, rpc_rx) = watch::channel(None);
        let (detected, detected_rx) = watch::channel(None);
        let (shown, mut receiver) = watch::channel(None);
        let (custom, custom_rx) = watch::channel(None);
        let (found, mut running) = watch::channel(None);
        let worker = tokio::spawn(async move {
            combine(
                custom_rx,
                watch::channel(None).1,
                rpc_rx,
                detected_rx,
                shown,
                &found,
            )
            .await;
        });
        let game = Arc::new(json!({"type":0,"name":"Game"}));
        detected.send_replace(Some(game.clone()));
        receiver.changed().await.unwrap();
        assert_eq!(receiver.borrow_and_update().as_ref(), Some(&game));
        assert_eq!(running.borrow_and_update().as_ref(), Some(&game));
        let rich = Arc::new(json!({"type":0,"name":"Game","details":"In match"}));
        rpc.send_replace(Some(rich.clone()));
        receiver.changed().await.unwrap();
        assert_eq!(receiver.borrow_and_update().as_ref(), Some(&rich));
        // Quests hear only what detection found, never Rich Presence.
        assert_eq!(running.borrow_and_update().as_ref(), Some(&game));
        // A source that dies without clearing must not leave a stale activity.
        drop(rpc);
        receiver.changed().await.unwrap();
        assert_eq!(receiver.borrow_and_update().as_ref(), Some(&game));
        // The Custom Activity goes before both.
        let chosen = Arc::new(json!({"type":3,"name":"Show"}));
        custom.send_replace(Some(chosen.clone()));
        receiver.changed().await.unwrap();
        assert_eq!(receiver.borrow_and_update().as_ref(), Some(&chosen));
        assert_eq!(running.borrow_and_update().as_ref(), Some(&game));
        custom.send_replace(None);
        receiver.changed().await.unwrap();
        assert_eq!(receiver.borrow_and_update().as_ref(), Some(&game));
        detected.send_replace(None);
        receiver.changed().await.unwrap();
        assert!(receiver.borrow_and_update().is_none());
        drop(receiver);
        worker.await.unwrap();
        assert!(detected.is_closed());
    }

    #[test]
    fn names_the_game_an_activity_plays() {
        assert_eq!(
            Playing::of(&json!({"type":0,"name":" Game ","timestamps":{"start":5}})),
            Some(Playing {
                name: "Game".into(),
                started_ms: Some(5)
            })
        );
        assert_eq!(Playing::of(&json!({"type":0,"name":" "})), None);
    }
}
