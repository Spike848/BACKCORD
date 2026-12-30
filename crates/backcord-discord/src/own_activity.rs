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

use crate::{api::Api, game_detection::Scan, service::Snapshot};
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

fn note_seen(name: &str) {
    let name = name.trim();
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

/// The games running, as one session of the account knows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Running {
    /// The session's number, from 1 up; 0 before any.
    pub session: u64,
    /// By name, the one detection shows first.
    pub games: Arc<[String]>,
    /// This session looked for games already, or won't: until then none
    /// named says nothing.
    pub looked: bool,
}

static RUNNING: LazyLock<watch::Sender<Running>> =
    LazyLock::new(|| watch::channel(Running::default()).0);

/// The games running now, told as they change, for the window's per-game
/// settings: every one detection found, one a program says over Rich
/// Presence and the Activity open here, whether Ignore Activities or a Custom
/// Activity keeps them off the profile or not. They're looked for only while
/// the account shares the game it plays, and none runs meanwhile, nor once
/// its session is gone.
pub fn running() -> watch::Receiver<Running> {
    RUNNING.subscribe()
}

/// One session's say in the games running. The next session's silences it,
/// and with it goes what it said, however the session ended.
struct Teller {
    to: watch::Sender<Running>,
    session: u64,
}

impl Teller {
    /// The say goes to a new session, for which none runs yet.
    fn new(to: watch::Sender<Running>) -> Self {
        let mut session = 0;
        to.send_modify(|running| {
            session = running.session + 1;
            *running = Running {
                session,
                ..Running::default()
            };
        });
        Self { to, session }
    }

    fn tell(&self, games: &[String], looked: bool) {
        self.to.send_if_modified(|running| {
            let changed = running.session == self.session
                && (*running.games != *games || running.looked != looked);
            if changed {
                running.games = games.into();
                running.looked = looked;
            }
            changed
        });
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.tell(&[], false);
    }
}

/// The names `found` by detection, then those of what's `said`, each once.
fn names(found: &[String], said: [&Activity; 2]) -> Vec<String> {
    let said = said
        .into_iter()
        .flatten()
        .map(|game| game["name"].as_str().unwrap_or_default());
    let mut names: Vec<String> = Vec::new();
    for name in found.iter().map(String::as_str).chain(said) {
        let name = name.trim();
        if !name.is_empty() && !names.iter().any(|known| same_name(known, name)) {
            names.push(name.to_owned());
        }
    }
    names
}

/// What the main window's session last said of the games running, in a chat
/// window.
static FROM_MAIN: LazyLock<watch::Sender<Scan>> =
    LazyLock::new(|| watch::channel(Scan::default()).0);

/// A chat window hears from the main window which `games` run, and whether
/// that one `looked` for them already: two looking would find the same ones.
pub fn told_by_main(games: &[String], looked: bool) {
    FROM_MAIN.send_if_modified(|scan| {
        let changed = *scan.games != *games || scan.looked != looked;
        if changed {
            *scan = Scan {
                games: games.into(),
                looked,
            };
        }
        changed
    });
}

/// In place of detection in a chat window: what the main window found, and
/// no game to show on the profile, where the main window's session shows it.
fn detected_by_main() -> (watch::Receiver<Activity>, watch::Receiver<Scan>) {
    (watch::channel(None).1, FROM_MAIN.subscribe())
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
///
/// A chat window runs neither the server nor detection, which are the main
/// window's: that one tells it the games running ([`told_by_main`]).
pub(crate) fn start(
    api: Arc<Api>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    shown: watch::Receiver<bool>,
    bridge: Arc<crate::service::RpcBridge>,
    found: watch::Sender<Activity>,
    gaming: watch::Sender<bool>,
) -> watch::Receiver<Activity> {
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = (snapshots, bridge);
    let (activity, receiver) = watch::channel(None);
    // Here, not in the task: sessions count in the order they start.
    let teller = Teller::new(RUNNING.clone());
    let chat_window = crate::service::chat_window();
    tokio::spawn(async move {
        #[cfg(any(target_os = "linux", windows))]
        let rpc = if chat_window {
            watch::channel(None).1
        } else {
            crate::rpc::start(api.clone(), snapshots, bridge)
        };
        #[cfg(not(any(target_os = "linux", windows)))]
        let (_rpc, rpc) = watch::channel(None);
        let sources = || {
            let (detected, scans) = if chat_window {
                detected_by_main()
            } else {
                crate::game_detection::start(api.clone())
            };
            Sources {
                custom: crate::custom_activity::start(api.clone()),
                embedded: EMBEDDED.subscribe(),
                rpc: rpc.clone(),
                detected,
                scans,
                farmed: crate::badge_farm::shown(),
                ignored: IGNORED.subscribe(),
            }
        };
        share(teller, shown, activity, &found, &gaming, sources).await;
    });
    receiver
}

/// Shares what `sources` make while `shown` holds, until `activity`'s
/// receiver goes, and `teller` with it.
async fn share(
    teller: Teller,
    mut shown: watch::Receiver<bool>,
    activity: watch::Sender<Activity>,
    found: &watch::Sender<Activity>,
    gaming: &watch::Sender<bool>,
    mut sources: impl FnMut() -> Sources,
) {
    loop {
        if *shown.borrow_and_update() {
            tokio::select! {
                () = combine(sources(), activity.clone(), found, gaming, &teller) => return,
                () = hidden(&mut shown) => {}
            }
            activity.send_replace(None);
            found.send_replace(None);
            gaming.send_replace(false);
            teller.tell(&[], false);
        } else {
            tokio::select! {
                () = activity.closed() => return,
                result = shown.changed() => if result.is_err() { return; },
            }
        }
    }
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
    /// Every game detection finds running, `detected` among them.
    scans: watch::Receiver<Scan>,
    /// BadgeFarmer's game, shown as detection's would be.
    farmed: watch::Receiver<Activity>,
    ignored: watch::Receiver<Ignored>,
}

async fn combine(
    sources: Sources,
    shown: watch::Sender<Activity>,
    found: &watch::Sender<Activity>,
    gaming: &watch::Sender<bool>,
    teller: &Teller,
) {
    let Sources {
        mut custom,
        mut embedded,
        mut rpc,
        mut detected,
        mut scans,
        mut farmed,
        mut ignored,
    } = sources;
    let mut farmed_open = true;
    let mut custom_open = true;
    let mut embedded_open = true;
    let mut rpc_open = true;
    let mut detection_open = true;
    let mut scans_open = true;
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
            note_seen(game["name"].as_str().unwrap_or_default());
        }
        {
            // Not BadgeFarmer's, which doesn't run.
            let scan = scans.borrow().clone();
            let names = names(&scan.games, [&games[1], &games[0]]);
            for name in &names {
                note_seen(name);
            }
            teller.tell(&names, scan.looked);
        }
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
            result = scans.changed(), if scans_open => scans_open = result.is_ok(),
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
        let found = ["Chess".to_owned(), "Go".to_owned()];
        assert_eq!(
            names(&found, [&game(" chess "), &game("Putt Party")]),
            ["Chess", "Go", "Putt Party"]
        );
        assert!(names(&[], [&None, &game("  ")]).is_empty());
    }

    /// Real processes found by the detection itself, through what a session
    /// shares: every one runs, not the shown one alone, and none does
    /// once the session is gone, sharing stops, or the next session starts
    /// with it off.
    #[tokio::test]
    async fn every_game_runs_until_its_session_ends_or_stops_sharing() {
        let mut games = crate::game_detection::tests::Games::start(&["First", "Second"]);
        let scan = games.scan();
        let (told, mut running) = watch::channel(Running::default());
        let session = |shares: bool| {
            let teller = Teller::new(told.clone());
            let (shown, share_it) = watch::channel(shares);
            let (activity, receiver) = watch::channel(None);
            let scan = scan.clone();
            let work = tokio::spawn(async move {
                let sources = move || Sources {
                    custom: watch::channel(None).1,
                    embedded: watch::channel(None).1,
                    rpc: watch::channel(None).1,
                    detected: watch::channel(None).1,
                    scans: watch::channel(scan.clone()).1,
                    farmed: watch::channel(None).1,
                    ignored: watch::channel(Ignored::default()).1,
                };
                let (found, gaming) = (watch::channel(None).0, watch::channel(false).0);
                share(teller, share_it, activity, &found, &gaming, sources).await;
            });
            (shown, receiver, work)
        };
        let (shown, receiver, work) = session(true);
        let both = running.wait_for(|now| now.looked).await.unwrap().clone();
        assert_eq!(both.games, scan.games);
        assert_eq!(both.games.len(), 2);
        // Sharing turned off, then on again.
        shown.send_replace(false);
        running.wait_for(|now| now.games.is_empty()).await.unwrap();
        shown.send_replace(true);
        running.wait_for(|now| now.looked).await.unwrap();
        // Signed out: its receiver goes.
        drop(receiver);
        work.await.unwrap();
        assert!(running.borrow_and_update().games.is_empty());
        // Another account, sharing nothing, before the old session ends: it
        // clears at once, and the old one's end changes nothing of its own.
        let (_shown, receiver, work) = session(true);
        running.wait_for(|now| now.looked).await.unwrap();
        let (_off, _off_receiver, _off_work) = session(false);
        let cleared = running.borrow_and_update().clone();
        assert!(cleared.games.is_empty() && !cleared.looked);
        let (_next, _next_receiver, _next_work) = session(true);
        let next = running.wait_for(|now| now.looked).await.unwrap().clone();
        drop(receiver);
        work.await.unwrap();
        assert_eq!(
            *running.borrow(),
            next,
            "an old session's end is not the new one's"
        );
    }

    /// A chat window's session names the games the main window found, with the
    /// Activity open in it, and says it looked only once that one did: the
    /// keys that talk wait for it.
    #[tokio::test]
    async fn a_chat_windows_session_runs_the_games_the_main_window_tells() {
        let (told, mut running) = watch::channel(Running::default());
        let (embedded, embedded_rx) = watch::channel(None);
        let (activity, mut receiver) = watch::channel(None);
        let (_shown, share_it) = watch::channel(true);
        let teller = Teller::new(told);
        let _work = tokio::spawn(async move {
            let sources = move || {
                let (detected, scans) = detected_by_main();
                Sources {
                    custom: watch::channel(None).1,
                    embedded: embedded_rx.clone(),
                    rpc: watch::channel(None).1,
                    detected,
                    scans,
                    farmed: watch::channel(None).1,
                    ignored: watch::channel(Ignored::default()).1,
                }
            };
            let (found, gaming) = (watch::channel(None).0, watch::channel(false).0);
            share(teller, share_it, activity, &found, &gaming, sources).await;
        });
        embedded.send_replace(Some(Arc::new(json!({"type": 0, "name": "Putt Party"}))));
        let before = running
            .wait_for(|now| !now.games.is_empty())
            .await
            .unwrap()
            .clone();
        assert!(!before.looked, "the main window said nothing yet");
        told_by_main(&["Chess".into()], true);
        let now = running.wait_for(|now| now.looked).await.unwrap().clone();
        assert_eq!(*now.games, ["Chess".to_owned(), "Putt Party".to_owned()]);
        // The profile shows only what's open here: Chess is the main
        // window's session's to show.
        let shown = receiver.wait_for(Option::is_some).await.unwrap().clone();
        assert_eq!(shown.unwrap()["name"], "Putt Party");
        told_by_main(&[], true);
        running
            .wait_for(|now| *now.games == ["Putt Party".to_owned()])
            .await
            .unwrap();
        told_by_main(&[], false);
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
                    scans: watch::channel(Default::default()).1,
                    farmed: watch::channel(None).1,
                    ignored: watch::channel(Ignored::default()).1,
                },
                shown,
                &found,
                &gaming,
                &Teller::new(watch::channel(Running::default()).0),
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
                    scans: watch::channel(Default::default()).1,
                    farmed: watch::channel(None).1,
                    ignored,
                },
                shown,
                &found,
                &gaming,
                &Teller::new(watch::channel(Running::default()).0),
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
