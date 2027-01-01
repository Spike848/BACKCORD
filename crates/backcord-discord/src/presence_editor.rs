//! RPC Editor and RPC Mirror, as Equicord's RPCEditor and RpcMirror do.
//!
//! RPC Editor changes the activity this account shows, by its name: its
//! type (Playing, Listening, Watching, Competing), its name, its details
//! and its state, as rules written in Settings' Plugins say. A rule is
//! `Name | type | new name | details | state`, the parts after the name
//! optional and an empty one kept as it was; rules are apart by `;` or
//! lines.
//!
//! RPC Mirror shares the game one account shows with the others signed in
//! here (Account Windows): an account showing none shows another's. The
//! local RPC server only answers one of them, so a game's Rich Presence
//! reaches them all. Each account's window is a BACKCORD of its own, so while
//! it's on each leaves what it shows in its data folder ([`MIRROR`]), and looks
//! for the others' there.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use tokio::sync::watch;

type Activity = Option<Arc<Value>>;

/// One RPC Editor rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    /// The activity's name it changes, compared without case.
    pub from: String,
    /// Discord's activity type it shows as.
    pub kind: Option<u8>,
    pub name: Option<String>,
    pub details: Option<String>,
    pub state: Option<String>,
}

/// What RPC Editor and RPC Mirror do now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Editing {
    pub edits: Vec<Edit>,
    pub mirror: bool,
}

/// An activity type as written: playing, listening, watching or competing.
pub fn kind_of(word: &str) -> Option<u8> {
    match word.trim().to_lowercase().as_str() {
        "playing" | "play" | "0" => Some(0),
        "listening" | "listen" | "2" => Some(2),
        "watching" | "watch" | "3" => Some(3),
        "competing" | "compete" | "5" => Some(5),
        _ => None,
    }
}

/// RPC Editor's rules as written; those without a name are left out.
pub fn parse_edits(written: &str) -> Vec<Edit> {
    written
        .split([';', '\n'])
        .filter_map(|rule| {
            let mut parts = rule.split('|').map(str::trim);
            let from = parts.next().filter(|from| !from.is_empty())?.to_owned();
            let mut part = || {
                parts
                    .next()
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned)
            };
            let kind = part().and_then(|kind| kind_of(&kind));
            Some(Edit {
                from,
                kind,
                name: part(),
                details: part(),
                state: part(),
            })
        })
        .collect()
}

static EDITING: LazyLock<watch::Sender<Editing>> =
    LazyLock::new(|| watch::channel(Editing::default()).0);

/// Follows `editing` at once.
pub fn set_editing(editing: Editing) {
    EDITING.send_if_modified(|old| {
        let changed = *old != editing;
        if changed {
            *old = editing;
        }
        changed
    });
}

/// `activity` as the first rule naming it changes it, if one does. A
/// custom status is never changed.
pub(crate) fn edit(activity: &Value, edits: &[Edit]) -> Option<Value> {
    if activity["type"] == 4 {
        return None;
    }
    let name = activity["name"].as_str()?;
    let rule = edits
        .iter()
        .find(|rule| crate::own_activity::same_name(&rule.from, name))?;
    let mut edited = activity.clone();
    if let Some(kind) = rule.kind {
        edited["type"] = json!(kind);
    }
    let clip = crate::spotify::clip;
    if let Some(name) = &rule.name {
        edited["name"] = json!(clip(name));
    }
    if let Some(details) = &rule.details {
        edited["details"] = json!(clip(details));
    }
    if let Some(state) = &rule.state {
        edited["state"] = json!(clip(state));
    }
    Some(edited)
}

/// Each session's own activity, edited, by its place.
type Shared = Vec<(u64, Arc<Value>)>;

/// What each session shows of its own, for RPC Mirror.
static SHARED: LazyLock<watch::Sender<Shared>> = LazyLock::new(|| watch::channel(Vec::new()).0);
static NEXT: AtomicU64 = AtomicU64::new(0);

/// The place in [`SHARED`] of what another BACKCORD on this computer shows.
const ELSEWHERE: u64 = u64::MAX;
/// What an account shows, in its window's data folder.
const MIRROR: &str = "rpc-mirror.json";
/// How often the others' are looked at, how often one's own is written again
/// to say it still runs, and after how long one that wasn't is of a window
/// that closed.
const LOOK: Duration = Duration::from_secs(3);
const ALIVE: Duration = Duration::from_secs(20);
const GONE: Duration = Duration::from_secs(60);
/// The largest taken.
const LARGEST: u64 = 64 * 1024;

/// This window's data folder, and the main window's, which holds those of
/// the accounts' windows in `windows`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Folders {
    own: PathBuf,
    main: PathBuf,
}

static FOLDERS: LazyLock<watch::Sender<Option<Folders>>> = LazyLock::new(|| watch::channel(None).0);

/// Says where RPC Mirror finds the other accounts' windows.
pub fn set_folders(own: PathBuf, main: PathBuf) {
    FOLDERS.send_replace(Some(Folders { own, main }));
}

impl Folders {
    /// The other windows' folders, the main one's first.
    fn others(&self) -> Vec<PathBuf> {
        let windows = std::fs::read_dir(self.main.join("windows"));
        let mut others: Vec<PathBuf> = windows
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        others.sort();
        others.insert(0, self.main.clone());
        others.retain(|folder| *folder != self.own);
        others
    }

    /// Leaves `mine` for the others, or takes it away.
    fn leave(&self, mine: Option<&Value>) {
        let place = self.own.join(MIRROR);
        let left = match mine {
            // Whole or not there, for who reads it meanwhile.
            Some(mine) => {
                let beside = self.own.join("rpc-mirror.tmp");
                std::fs::write(&beside, mine.to_string())
                    .and_then(|()| std::fs::rename(&beside, &place))
            }
            None => std::fs::remove_file(&place),
        };
        if let Err(error) = left
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::debug!(%error, "the other accounts won't show this one's activity");
        }
    }

    /// What the first of the others that shows one does.
    fn seen(&self) -> Option<Value> {
        self.others().iter().find_map(|folder| shown_in(folder))
    }
}

/// What the window on `folder` shows, while it runs.
fn shown_in(folder: &Path) -> Option<Value> {
    let place = folder.join(MIRROR);
    let file = std::fs::metadata(&place).ok()?;
    let old = file.modified().ok()?.elapsed().unwrap_or_default() >= GONE;
    if old || file.len() > LARGEST {
        return None;
    }
    serde_json::from_slice::<Value>(&std::fs::read(&place).ok()?)
        .ok()
        .filter(Value::is_object)
}

/// While RPC Mirror is on, leaves what this BACKCORD's account shows for the
/// others' windows and takes theirs in.
async fn exchange() {
    let mut editing = EDITING.subscribe();
    let mut folders = FOLDERS.subscribe();
    let mut shared = SHARED.subscribe();
    // What's in the file, and since when.
    let mut left: Option<(Folders, Arc<Value>, Instant)> = None;
    loop {
        let on = editing.borrow_and_update().mirror;
        let among = folders.borrow_and_update().clone().filter(|_| on);
        let mine = shared
            .borrow_and_update()
            .iter()
            .find(|(place, _)| *place != ELSEWHERE)
            .map(|(_, activity)| activity.clone());
        let Some(among) = among else {
            if let Some((before, ..)) = left.take() {
                before.leave(None);
            }
            share(ELSEWHERE, None);
            tokio::select! {
                Ok(()) = editing.changed() => {}
                Ok(()) = folders.changed() => {}
                else => return,
            }
            continue;
        };
        let stands = match (&left, &mine) {
            (Some((_, before, since)), Some(mine)) => before == mine && since.elapsed() < ALIVE,
            (None, None) => true,
            _ => false,
        };
        let (here, written) = (among.clone(), mine.clone());
        let seen = tokio::task::spawn_blocking(move || {
            if !stands {
                here.leave(written.as_deref());
            }
            here.seen()
        });
        let seen = seen.await.ok().flatten().map(Arc::new);
        if !stands {
            left = mine.map(|mine| (among, mine, Instant::now()));
        }
        share(ELSEWHERE, seen.as_ref());
        tokio::select! {
            () = tokio::time::sleep(LOOK) => {}
            Ok(()) = editing.changed() => {}
            Ok(()) = shared.changed() => {}
        }
    }
}

fn share(place: u64, mine: Option<&Arc<Value>>) {
    SHARED.send_if_modified(|shared| {
        let at = shared.iter().position(|(kept, _)| *kept == place);
        match (at, mine) {
            (Some(at), Some(mine)) if shared[at].1 == *mine => false,
            (Some(at), Some(mine)) => {
                shared[at].1 = mine.clone();
                true
            }
            (None, Some(mine)) => {
                shared.push((place, mine.clone()));
                true
            }
            (Some(at), None) => {
                shared.remove(at);
                true
            }
            (None, None) => false,
        }
    });
}

/// Gives `own` as RPC Editor changes it, or another session's while it's
/// none and RPC Mirror is on, until the receiver goes.
pub(crate) fn start(own: watch::Receiver<Activity>) -> watch::Receiver<Activity> {
    let (shown, receiver) = watch::channel(own.borrow().clone());
    let follows = follow(
        own,
        EDITING.subscribe(),
        SHARED.subscribe(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        shown,
    );
    tokio::spawn(async {
        tokio::select! {
            () = follows => {}
            () = exchange() => {}
        }
    });
    receiver
}

async fn follow(
    mut own: watch::Receiver<Activity>,
    mut editing: watch::Receiver<Editing>,
    mut shared: watch::Receiver<Shared>,
    place: u64,
    shown: watch::Sender<Activity>,
) {
    let (mut own_open, mut editing_open, mut shared_open) = (true, true, true);
    loop {
        let rules = editing.borrow_and_update().clone();
        let mine = own_open
            .then(|| own.borrow_and_update().clone())
            .flatten()
            .map(|activity| {
                edit(&activity, &rules.edits)
                    .map(Arc::new)
                    .unwrap_or(activity)
            });
        share(place, mine.as_ref());
        let mirrored = shared
            .borrow_and_update()
            .iter()
            .find(|(other, _)| *other != place)
            .map(|(_, activity)| activity.clone());
        let next = mine.or_else(|| mirrored.filter(|_| rules.mirror));
        shown.send_if_modified(|old| {
            let changed = *old != next;
            *old = next;
            changed
        });
        tokio::select! {
            () = shown.closed() => break,
            result = own.changed(), if own_open => own_open = result.is_ok(),
            result = editing.changed(), if editing_open => editing_open = result.is_ok(),
            result = shared.changed(), if shared_open => shared_open = result.is_ok(),
        }
    }
    share(place, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_read_as_written() {
        let edits = parse_edits("Minecraft | watching | | Building ; osu!|listening|Music\n | x");
        assert_eq!(
            edits,
            vec![
                Edit {
                    from: "Minecraft".into(),
                    kind: Some(3),
                    name: None,
                    details: Some("Building".into()),
                    state: None,
                },
                Edit {
                    from: "osu!".into(),
                    kind: Some(2),
                    name: Some("Music".into()),
                    details: None,
                    state: None,
                },
            ]
        );
        assert_eq!(kind_of("Competing"), Some(5));
        assert_eq!(kind_of("streaming"), None);
    }

    #[test]
    fn a_rule_changes_only_the_activity_it_names() {
        let edits = parse_edits("game | listening | Tunes | | Chilling");
        let game = json!({"type": 0, "name": "GAME", "details": "Level 1"});
        let edited = edit(&game, &edits).expect("changed");
        assert_eq!(
            edited,
            json!({"type": 2, "name": "Tunes", "details": "Level 1", "state": "Chilling"})
        );
        assert_eq!(edit(&json!({"type": 0, "name": "Other"}), &edits), None);
        assert_eq!(edit(&json!({"type": 4, "name": "game"}), &edits), None);
    }

    #[tokio::test]
    async fn the_mirror_shows_another_sessions_game_while_this_one_has_none() {
        let (editing, editing_rx) = watch::channel(Editing::default());
        let (shared_tx, shared_rx) = watch::channel(Vec::new());
        let (own, own_rx) = watch::channel(None);
        let (shown, mut out) = watch::channel(None);
        let worker = tokio::spawn(follow(own_rx, editing_rx, shared_rx, 7, shown));
        let theirs = Arc::new(json!({"type": 0, "name": "Theirs"}));
        shared_tx.send_replace(vec![(8, theirs.clone())]);
        // Off, nothing shows.
        tokio::task::yield_now().await;
        assert!(out.borrow_and_update().is_none());
        editing.send_replace(Editing {
            edits: Vec::new(),
            mirror: true,
        });
        out.changed().await.unwrap();
        assert_eq!(out.borrow_and_update().as_ref(), Some(&theirs));
        let mine = Arc::new(json!({"type": 0, "name": "Mine"}));
        own.send_replace(Some(mine.clone()));
        out.changed().await.unwrap();
        assert_eq!(out.borrow_and_update().as_ref(), Some(&mine));
        drop(out);
        worker.await.unwrap();
    }

    /// Each account's window is a program of its own: what one shows reaches
    /// the others through its folder, until it shows none or closes.
    #[test]
    fn what_an_accounts_window_shows_reaches_the_others() {
        let main = tempfile::tempdir().expect("a folder");
        let folders = |own: PathBuf| {
            std::fs::create_dir_all(&own).expect("its folder");
            Folders {
                own,
                main: main.path().to_owned(),
            }
        };
        let first = folders(main.path().to_owned());
        let second = folders(main.path().join("windows").join("7"));
        let third = folders(main.path().join("windows").join("8"));
        let game = json!({"name": "Chess", "type": 0});
        second.leave(Some(&game));
        assert_eq!(first.seen(), Some(game.clone()));
        assert_eq!(third.seen(), Some(game.clone()));
        assert_eq!(second.seen(), None, "not its own");
        // One that closed without taking it away.
        let left = second.own.join(MIRROR);
        let file = std::fs::File::options().write(true).open(&left);
        let before = std::time::SystemTime::now() - GONE;
        file.and_then(|file| file.set_modified(before))
            .expect("made old");
        assert_eq!(first.seen(), None);
        second.leave(Some(&game));
        assert_eq!(first.seen(), Some(game));
        second.leave(None);
        assert_eq!(first.seen(), None);
        std::fs::write(&left, "[").expect("written");
        assert_eq!(first.seen(), None);
    }
}
