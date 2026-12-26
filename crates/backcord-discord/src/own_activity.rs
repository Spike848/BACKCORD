//! The game this account shares: the Custom Activity chosen, else what a
//! game says over Rich Presence, or else the game detection finds. The
//! account's `show_current_game` setting turns them on and off; the custom
//! status stays apart from them. The local RPC server runs either way, for
//! discord.com's links and games' invites: only what its games say waits
//! for sharing.
//!
//! Ignore Activities ([`Ignored`]) keeps games and activities, by name,
//! off the profile, as Equicord's IgnoreActivities does: a game ignored gives
//! way to the next source's. The Custom Activity is chosen on purpose, so it
//! always shows. The names seen this run are kept ([`seen`]) for Settings to
//! list.

use crate::{api::Api, service::Snapshot};
use serde_json::Value;
use std::sync::{Arc, LazyLock, RwLock};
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

/// Stream Deck (Plugins) is on: the local RPC server also answers what
/// Elgato's Discord plugin asks beyond mute and deafen (`rpc/stream_deck.rs`).
static STREAM_DECK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns Stream Deck's RPC commands on or off.
pub fn stream_deck(on: bool) {
    STREAM_DECK.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether Stream Deck's RPC commands are answered.
pub fn stream_deck_on() -> bool {
    STREAM_DECK.load(std::sync::atomic::Ordering::Relaxed)
}

/// Ignore Activities: the names kept off the profile, or with `only`, the
/// only ones that show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ignored {
    /// Names as written; compared without case.
    pub names: Vec<String>,
    /// Every game and activity is ignored but those named.
    pub only: bool,
}

impl Ignored {
    /// Whether `activity` may show.
    fn shows(&self, activity: &Value) -> bool {
        if self.names.is_empty() && !self.only {
            return true;
        }
        let name = activity["name"].as_str().unwrap_or_default().trim();
        let named = self.names.iter().any(|listed| same_name(listed, name));
        named == self.only
    }
}

/// Whether two names are the same but for case and the spaces around them.
pub fn same_name(a: &str, b: &str) -> bool {
    a.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .eq(b.trim().chars().flat_map(char::to_lowercase))
}

static IGNORED: LazyLock<watch::Sender<Ignored>> =
    LazyLock::new(|| watch::channel(Ignored::default()).0);

/// Sets what Ignore Activities keeps off the profile; sharing follows at once.
pub fn set_ignored(ignored: Ignored) {
    IGNORED.send_if_modified(|old| {
        let changed = *old != ignored;
        if changed {
            *old = ignored;
        }
        changed
    });
}

/// The names of the games and activities seen this run, at most this many.
const SEEN_MOST: usize = 50;

static SEEN: LazyLock<RwLock<Arc<[String]>>> = LazyLock::new(RwLock::default);

/// The games and activities a game said, an Activity open here showed or
/// detection found this run, ignored or not, oldest first: none of the
/// Custom Activity's.
pub fn seen() -> Arc<[String]> {
    SEEN.read().map(|seen| seen.clone()).unwrap_or_default()
}

fn note_seen(activity: &Value) {
    let Some(name) = activity["name"].as_str().map(str::trim) else {
        return;
    };
    let known = |seen: &[String]| name.is_empty() || seen.iter().any(|one| same_name(one, name));
    if SEEN.read().is_ok_and(|seen| known(&seen)) {
        return;
    }
    if let Ok(mut seen) = SEEN.write()
        && !known(&seen)
    {
        let skip = (seen.len() + 1).saturating_sub(SEEN_MOST);
        let mut names: Vec<String> = seen.iter().skip(skip).cloned().collect();
        names.push(name.to_owned());
        *seen = names.into();
    }
}

static RUNNING: LazyLock<watch::Sender<Arc<[String]>>> =
    LazyLock::new(|| watch::channel(Arc::default()).0);

/// The games running now, by name, told as they change, for the window's
/// per-game settings: the one detection found, one a program says over Rich
/// Presence and the Activity open here, whether Ignore Activities or a Custom
/// Activity keeps them off the profile or not. They're looked for only while
/// the account shares the game it plays, and none runs meanwhile.
pub fn running() -> watch::Receiver<Arc<[String]>> {
    RUNNING.subscribe()
}

/// Each activity's name among `games`, once.
fn names(games: [&Activity; 3]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for game in games.into_iter().flatten() {
        let name = game["name"].as_str().unwrap_or_default().trim();
        if !name.is_empty() && !names.iter().any(|known| same_name(known, name)) {
            names.push(name.to_owned());
        }
    }
    names
}

fn tell_running(names: &[String]) {
    RUNNING.send_if_modified(|old| {
        let changed = **old != *names;
        if changed {
            *old = names.into();
        }
        changed
    });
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

/// No RPC: the local RPC server isn't started, from the next start.
static LOCAL_RPC_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// No RPC: `off` keeps the local RPC server (Rich Presence for games and
/// apps) from starting with the next session.
pub fn set_local_rpc_off(off: bool) {
    LOCAL_RPC_OFF.store(off, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn local_rpc_off() -> bool {
    LOCAL_RPC_OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// Runs the local RPC server, and detection while `shown` holds, and gives
/// the activity they make while it holds, until the receiver goes. `found`
/// hears the game detection alone finds running, which quests count: never
/// a Custom Activity or what a program says over Rich Presence. `gaming`
/// hears whether a game shows, or would but for the Custom Activity before
/// it: one detection found, one a program says or the Activity open here,
/// unless Ignore Activities keeps it off.
pub(crate) fn start(
    api: Arc<Api>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    mut shown: watch::Receiver<bool>,
    bridge: Arc<crate::service::RpcBridge>,
    found: watch::Sender<Activity>,
    gaming: watch::Sender<bool>,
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
                let farmed = crate::badge_farm::shown();
                tokio::select! {
                    () = combine(
                        Sources { custom, embedded, rpc: rpc.clone(), detected, farmed, ignored: IGNORED.subscribe() },
                        activity.clone(),
                        &found,
                        &gaming,
                    ) => return,
                    () = hidden(&mut shown) => {}
                }
                activity.send_replace(None);
                found.send_replace(None);
                gaming.send_replace(false);
                tell_running(&[]);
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

/// What [`combine`] chooses from, first to last, and what it leaves out.
struct Sources {
    custom: watch::Receiver<Activity>,
    embedded: watch::Receiver<Activity>,
    rpc: watch::Receiver<Activity>,
    detected: watch::Receiver<Activity>,
    /// BadgeFarmer's game, shown as detection's would be.
    farmed: watch::Receiver<Activity>,
    ignored: watch::Receiver<Ignored>,
}

async fn combine(
    sources: Sources,
    shown: watch::Sender<Activity>,
    found: &watch::Sender<Activity>,
    gaming: &watch::Sender<bool>,
) {
    let Sources {
        mut custom,
        mut embedded,
        mut rpc,
        mut detected,
        mut farmed,
        mut ignored,
    } = sources;
    let mut farmed_open = true;
    let mut custom_open = true;
    let mut embedded_open = true;
    let mut rpc_open = true;
    let mut detection_open = true;
    let mut ignored_open = true;
    loop {
        let running = detection_open.then(|| detected.borrow().clone()).flatten();
        found.send_if_modified(|old| {
            let changed = *old != running;
            if changed {
                *old = running;
            }
            changed
        });
        let games = [
            embedded_open.then(|| embedded.borrow().clone()).flatten(),
            rpc_open.then(|| rpc.borrow().clone()).flatten(),
            detection_open.then(|| detected.borrow().clone()).flatten(),
            farmed_open.then(|| farmed.borrow().clone()).flatten(),
        ];
        for game in games.iter().flatten() {
            note_seen(game);
        }
        // Not BadgeFarmer's, which doesn't run.
        tell_running(&names([&games[2], &games[1], &games[0]]));
        let game = {
            let ignored = ignored.borrow_and_update();
            games.into_iter().flatten().find(|game| ignored.shows(game))
        };
        let playing = game.is_some();
        gaming.send_if_modified(|old| {
            let changed = *old != playing;
            *old = playing;
            changed
        });
        let next = custom_open
            .then(|| custom.borrow().clone())
            .flatten()
            .or(game);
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
            result = farmed.changed(), if farmed_open => farmed_open = result.is_ok(),
            result = ignored.changed(), if ignored_open => ignored_open = result.is_ok(),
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

    #[test]
    fn the_games_running_are_named_once_detections_first() {
        let game = |name: &str| Some(Arc::new(json!({"type": 0, "name": name})));
        assert_eq!(
            names([&game("Chess"), &game(" chess "), &game("Putt Party")]),
            ["Chess", "Putt Party"]
        );
        assert!(names([&None, &game("  "), &None]).is_empty());
    }

    #[tokio::test]
    async fn rpc_overrides_detection_and_disconnect_restores_it() {
        let (rpc, rpc_rx) = watch::channel(None);
        let (detected, detected_rx) = watch::channel(None);
        let (shown, mut receiver) = watch::channel(None);
        let (custom, custom_rx) = watch::channel(None);
        let (found, mut running) = watch::channel(None);
        let (gaming, _) = watch::channel(false);
        let worker = tokio::spawn(async move {
            combine(
                Sources {
                    custom: custom_rx,
                    embedded: watch::channel(None).1,
                    rpc: rpc_rx,
                    detected: detected_rx,
                    farmed: watch::channel(None).1,
                    ignored: watch::channel(Ignored::default()).1,
                },
                shown,
                &found,
                &gaming,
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

    #[tokio::test]
    async fn ignored_games_give_way_and_the_custom_activity_stays() {
        let (rpc, rpc_rx) = watch::channel(None);
        let (detected, detected_rx) = watch::channel(None);
        let (custom, custom_rx) = watch::channel(None);
        let (ignore, ignored) = watch::channel(Ignored::default());
        let (shown, mut receiver) = watch::channel(None);
        let (gaming, mut playing) = watch::channel(false);
        let worker = tokio::spawn(async move {
            let (found, _) = watch::channel(None);
            combine(
                Sources {
                    custom: custom_rx,
                    embedded: watch::channel(None).1,
                    rpc: rpc_rx,
                    detected: detected_rx,
                    farmed: watch::channel(None).1,
                    ignored,
                },
                shown,
                &found,
                &gaming,
            )
            .await;
        });
        let game = Arc::new(json!({"type":0,"name":"Game"}));
        let other = Arc::new(json!({"type":0,"name":"Other"}));
        detected.send_replace(Some(game.clone()));
        rpc.send_replace(Some(other.clone()));
        receiver.changed().await.unwrap();
        while receiver.borrow_and_update().as_ref() != Some(&other) {
            receiver.changed().await.unwrap();
        }
        // Ignored, Rich Presence gives way to what detection found.
        ignore.send_replace(Ignored {
            names: vec![" other ".into()],
            only: false,
        });
        receiver.changed().await.unwrap();
        assert_eq!(receiver.borrow_and_update().as_ref(), Some(&game));
        // Only those named: Other is the one that shows.
        ignore.send_replace(Ignored {
            names: vec!["OTHER".into()],
            only: true,
        });
        receiver.changed().await.unwrap();
        assert_eq!(receiver.borrow_and_update().as_ref(), Some(&other));
        ignore.send_replace(Ignored {
            names: vec![],
            only: true,
        });
        receiver.changed().await.unwrap();
        assert!(receiver.borrow_and_update().is_none());
        playing.changed().await.unwrap();
        assert!(
            !*playing.borrow_and_update(),
            "nothing plays as far as it shows"
        );
        // The Custom Activity is never ignored, but a game under it still
        // counts as one played.
        ignore.send_replace(Ignored::default());
        let chosen = Arc::new(json!({"type":3,"name":"Other"}));
        custom.send_replace(Some(chosen.clone()));
        while receiver.borrow_and_update().as_ref() != Some(&chosen) {
            receiver.changed().await.unwrap();
        }
        while !*playing.borrow_and_update() {
            playing.changed().await.unwrap();
        }
        let seen = seen();
        assert!(seen.iter().any(|name| name == "Game"));
        assert!(seen.iter().any(|name| name == "Other"));
        drop(receiver);
        worker.await.unwrap();
    }

    #[test]
    fn names_are_the_same_but_for_case() {
        assert!(same_name(" Élan ", "élan"));
        assert!(!same_name("Game", "Game 2"));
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
