//! What the programs and pages on the local RPC server (`rpc.rs`) may do
//! and who they are: which applications may send game invites from this
//! account, and the clients connected now, each of which can be cut off.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU16, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::Notify;

/// The most game invites an application sends in [`EVERY`], and the most
/// times it asks to be authorized.
const MOST: usize = 5;
const EVERY: Duration = Duration::from_secs(60);

/// What the person said of an application's game invites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inviter {
    Allowed,
    /// Refused in this run: not asked about again until the next.
    Refused,
    Unasked,
}

#[derive(Default)]
struct Inviters {
    allowed: BTreeSet<String>,
    refused: BTreeSet<String>,
    sent: HashMap<String, VecDeque<Instant>>,
    /// When each asked to be authorized.
    asked: HashMap<String, VecDeque<Instant>>,
}

static INVITERS: Mutex<Option<Inviters>> = Mutex::new(None);

fn inviters<T>(work: impl FnOnce(&mut Inviters) -> T) -> T {
    let mut kept = INVITERS.lock().unwrap_or_else(PoisonError::into_inner);
    work(kept.get_or_insert_default())
}

/// The applications, by id, that may send game invites: those the settings
/// keep.
pub fn set_inviters(ids: impl IntoIterator<Item = String>) {
    inviters(|kept| kept.allowed = ids.into_iter().collect());
}

/// The person's answer to an application asking to send game invites.
pub fn answer_inviter(id: &str, allow: bool) {
    inviters(|kept| {
        if allow {
            kept.refused.remove(id);
            kept.allowed.insert(id.to_owned());
        } else {
            kept.allowed.remove(id);
            kept.refused.insert(id.to_owned());
        }
    });
}

pub fn inviter(id: &str) -> Inviter {
    inviters(|kept| {
        if kept.allowed.contains(id) {
            Inviter::Allowed
        } else if kept.refused.contains(id) {
            Inviter::Refused
        } else {
            Inviter::Unasked
        }
    })
}

/// Counts an invite `id` sends at `now`; false when it sent too many.
pub fn count_invite(id: &str, now: Instant) -> bool {
    inviters(|kept| count(kept.sent.entry(id.to_owned()).or_default(), now))
}

/// Counts a time `id` asks to be authorized, at `now`; false when it asked
/// too many. One told no could otherwise bring its dialog, and the window,
/// back at once for ever.
pub fn count_question(id: &str, now: Instant) -> bool {
    inviters(|kept| count(kept.asked.entry(id.to_owned()).or_default(), now))
}

/// Adds `now` to `times`; false when [`MOST`] of them are of the last
/// [`EVERY`] already.
fn count(times: &mut VecDeque<Instant>, now: Instant) -> bool {
    while times
        .front()
        .is_some_and(|first| now.saturating_duration_since(*first) >= EVERY)
    {
        times.pop_front();
    }
    let may = times.len() < MOST;
    if may {
        times.push_back(now);
    }
    may
}

/// One connected to the local RPC server now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub id: u64,
    /// Its application's name, as Discord gives it.
    pub name: String,
    /// The web page's origin, for one that isn't a program.
    pub page: Option<String>,
}

/// The WebSocket server's port while it listens, else 0.
static WEB_PORT: AtomicU16 = AtomicU16::new(0);

/// The port the WebSocket server listens on, on 127.0.0.1.
pub fn web_port() -> Option<u16> {
    Some(WEB_PORT.load(Ordering::Relaxed)).filter(|port| *port != 0)
}

/// The WebSocket server listens on `port` now, or no longer does.
pub fn set_web_port(port: u16, listens: bool) {
    if listens {
        WEB_PORT.store(port, Ordering::Relaxed);
    } else {
        // Another one's port, started since, stays.
        let _ = WEB_PORT.compare_exchange(port, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

static CLIENTS: Mutex<Vec<(Client, Arc<Notify>)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

fn connected() -> MutexGuard<'static, Vec<(Client, Arc<Notify>)>> {
    CLIENTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Those connected now, oldest first.
pub fn clients() -> Vec<Client> {
    connected()
        .iter()
        .map(|(client, _)| client.clone())
        .collect()
}

/// Cuts one off; it may connect again.
pub fn disconnect(id: u64) {
    let mut connected = connected();
    if let Some(at) = connected.iter().position(|(client, _)| client.id == id) {
        connected.remove(at).1.notify_one();
    }
}

/// A client's place in [`clients`], left as it's dropped.
pub struct Connected {
    id: u64,
    cut: Arc<Notify>,
}

impl Connected {
    pub fn new(name: String, page: Option<String>) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let cut = Arc::new(Notify::new());
        connected().push((Client { id, name, page }, cut.clone()));
        Self { id, cut }
    }

    /// Waits until it's cut off.
    pub async fn cut(&self) {
        self.cut.notified().await;
    }
}

impl Drop for Connected {
    fn drop(&mut self) {
        connected().retain(|(client, _)| client.id != self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_applications_answer_is_kept() {
        let id = "test-answer";
        assert_eq!(inviter(id), Inviter::Unasked);
        answer_inviter(id, false);
        assert_eq!(inviter(id), Inviter::Refused);
        answer_inviter(id, true);
        assert_eq!(inviter(id), Inviter::Allowed);
    }

    #[test]
    fn invites_are_few_a_minute() {
        let (id, now) = ("test-count", Instant::now());
        for _ in 0..MOST {
            assert!(count_invite(id, now));
        }
        assert!(!count_invite(id, now));
        assert!(count_invite("test-count-other", now), "each its own");
        assert!(count_invite(id, now + EVERY));
    }

    #[test]
    fn questions_are_few_a_minute_and_counted_apart_from_invites() {
        let (id, now) = ("test-question", Instant::now());
        for _ in 0..MOST {
            assert!(count_question(id, now));
        }
        assert!(!count_question(id, now));
        assert!(count_invite(id, now));
        assert!(count_question("test-question-other", now), "each its own");
        assert!(count_question(id, now + EVERY));
    }

    #[tokio::test]
    async fn a_client_is_listed_until_it_goes_and_can_be_cut_off() {
        let client = Connected::new("Factorio".into(), None);
        let listed = |id| clients().iter().any(|client| client.id == id);
        assert!(listed(client.id));
        disconnect(client.id);
        assert!(!listed(client.id), "gone from the list at once");
        tokio::time::timeout(Duration::from_secs(5), client.cut())
            .await
            .expect("cut off");
        let id = client.id;
        drop(client);
        assert!(!listed(id));
    }
}
