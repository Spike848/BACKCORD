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
//! reaches them all.

use std::sync::{
    Arc, LazyLock,
    atomic::{AtomicU64, Ordering},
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
    tokio::spawn(follow(
        own,
        EDITING.subscribe(),
        SHARED.subscribe(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        shown,
    ));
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
}
