//! Auto Delete: this account's messages, sent anywhere while it's on, are
//! deleted once they're as old as it says. The messages waiting go to disk
//! as they come (`cache::auto_deletes`), encrypted for the login, so those
//! due while BACKCORD was closed go as it next connects. Turning it off
//! forgets those waiting: nothing more is deleted.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Notify;

use crate::{api::Api, cache::Owner};

/// How old a message gets before it goes, in ms; 0 while off.
static AFTER: AtomicU64 = AtomicU64::new(0);
/// When it was last turned on or off, in Unix ms, or 0 when that isn't
/// known: what was sent before stays, also when read back from disk.
static SINCE: AtomicU64 = AtomicU64::new(0);
/// timeAlog: each message's text is changed to [`BLANKED`] a moment
/// before it's deleted, so a logger that keeps deleted messages keeps
/// that rather than what it said.
static EDIT_FIRST: AtomicBool = AtomicBool::new(false);
/// What timeAlog changes a message to before it goes.
pub(crate) const BLANKED: &str = ".";
/// How long after that edit the message is deleted, so loggers see it.
const EDIT_LEAD_MS: u64 = 1_500;

/// timeAlog: Auto Delete's and Timed Messages' messages are edited to a
/// dot before they're deleted, or not.
pub fn set_edit_before_delete(on: bool) {
    EDIT_FIRST.store(on, Ordering::Relaxed);
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
/// Wakes the deleter: a message came, or the setting changed.
static WAKE: Notify = Notify::const_new();

/// Timed Messages: the next message this account sends in a channel goes
/// this long after it's sent: (channel, after, until when the arming holds),
/// in ms, and which window armed it ([`HERE`], or a chat window's number).
static ARMED: Mutex<Vec<(String, u64, u64, u64)>> = Mutex::new(Vec::new());
/// The window this BACKCORD is, in [`ARMED`].
const HERE: u64 = 0;
/// How long an armed channel waits for its message.
const ARMED_FOR_MS: u64 = 120_000;

/// Timed Messages: the next message this account sends in `channel` is
/// deleted `after_ms` after it's sent, whether Auto Delete is on or not.
pub fn arm_timed(channel: &str, after_ms: u64, held: std::time::Duration) {
    arm_timed_for(HERE, channel, after_ms, held);
}

/// [`arm_timed`] for the chat window numbered `window`, not 0, which
/// deletes nothing itself.
pub fn arm_timed_for(window: u64, channel: &str, after_ms: u64, held: std::time::Duration) {
    let until = super::now_ms()
        .saturating_add(held.as_millis() as u64)
        .saturating_add(ARMED_FOR_MS);
    ARMED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push((channel.to_owned(), after_ms, until, window));
}

/// Timed Messages: `channel`'s armed message wasn't sent.
pub fn disarm_timed(channel: &str) {
    disarm_timed_for(HERE, Some(channel));
}

/// [`disarm_timed`] for the chat window numbered `window`; with no channel,
/// all it armed: it ended, and what it hadn't sent never comes.
pub fn disarm_timed_for(window: u64, channel: Option<&str>) {
    ARMED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|(armed, _, _, by)| {
            *by != window || channel.is_some_and(|channel| armed != channel)
        });
}

#[cfg(test)]
thread_local! {
    /// Makes this test's thread a chat window.
    pub(crate) static AS_CHAT_WINDOW: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Whether this BACKCORD is a chat window (`chatwin::ROOM` in
/// backcord-iced). The queue and its file are the main window's: a chat
/// window went on deleting once Auto Delete was turned off there, and the
/// two wrote over each other's queue.
pub(crate) fn chat_window() -> bool {
    #[cfg(test)]
    if AS_CHAT_WINDOW.get() {
        return true;
    }
    *CHAT_WINDOW
}

/// What the environment says of it, asked once.
static CHAT_WINDOW: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    std::env::var_os("BACKCORD_CHAT_WINDOW").is_some_and(|room| !room.is_empty())
});

/// The arming of the channel a message of this account came in, taken.
fn take_armed(data: &Value, me: &str, now: u64) -> Option<u64> {
    if me.is_empty() || data["author"]["id"].as_str() != Some(me) {
        return None;
    }
    let channel = data["channel_id"].as_str()?;
    let mut armed = ARMED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    armed.retain(|(_, _, until, _)| *until > now);
    let at = armed.iter().position(|(armed, ..)| armed == channel)?;
    Some(armed.remove(at).1)
}

/// A failed delete is tried again this much later, and given up after
/// [`TRIES`].
const RETRY_MS: u64 = 60_000;
const TRIES: u8 = 3;

/// Turns Auto Delete on, deleting messages `after_ms` after they're sent,
/// or off with 0, which forgets those waiting. `since_ms` is when it was
/// last turned on or off, in Unix ms, or 0 when that isn't known: turned off
/// while not connected, or with another account, those waiting on disk are
/// forgotten by it.
pub fn set_auto_delete(after_ms: u64, since_ms: u64) {
    SINCE.store(since_ms, Ordering::Relaxed);
    AFTER.store(after_ms, Ordering::Relaxed);
    if after_ms == 0 {
        let mut queue = queue();
        if queue.loaded && queue.all().iter().any(|waiting| !waiting.timed) {
            // Timed Messages' own still go.
            queue.waiting.retain(|waiting| waiting.timed);
            queue.going.retain(|waiting| waiting.timed);
            queue.changed = true;
        }
    }
    WAKE.notify_one();
}

/// A message waiting to go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Waiting {
    pub channel: String,
    pub message: String,
    /// When it goes, in Unix ms.
    pub due: u64,
    #[serde(default)]
    pub tries: u8,
    /// Timed Messages' own, which goes even with Auto Delete off.
    #[serde(default)]
    pub timed: bool,
    /// How long before `due` that was settled, in ms: as the message came, or
    /// as a delete failed. 0 in a queue kept from before this was.
    #[serde(default)]
    pub rest: u64,
}

struct Queue {
    waiting: Vec<Waiting>,
    /// The kept ones were read from disk.
    loaded: bool,
    /// Changed since it was last written.
    changed: bool,
    /// Those being deleted, kept on disk until they are.
    going: Vec<Waiting>,
    /// Whose they are: the login's session, and the account when its login
    /// tells.
    owner: Option<Owner>,
    account: Option<String>,
    /// Which [`run`] deletes them: the last to start.
    run: u64,
}

impl Queue {
    const fn new() -> Self {
        Self {
            waiting: Vec::new(),
            loaded: false,
            changed: false,
            going: Vec::new(),
            owner: None,
            account: None,
            run: 0,
        }
    }

    /// All that waits, those being deleted too.
    fn all(&self) -> Vec<Waiting> {
        self.going.iter().chain(&self.waiting).cloned().collect()
    }

    /// Starts a [`run`] for `owner`, of `account`. The same account's
    /// messages stay; another's leave, never to be deleted as this one, and
    /// come back to be written when what's on disk isn't them.
    fn begin(
        &mut self,
        owner: Option<Owner>,
        account: Option<String>,
    ) -> Option<(Vec<Waiting>, Owner)> {
        let same = match (&self.owner, &owner) {
            (Some(before), Some(now)) => {
                before.same_login(now) || (account.is_some() && self.account == account)
            }
            (before, now) => before.is_none() && now.is_none(),
        };
        self.run += 1;
        self.waiting = self.all();
        self.going.clear();
        let mut left = None;
        if !same {
            let waiting = std::mem::take(&mut self.waiting);
            if self.loaded && self.changed {
                left = self.owner.take().map(|before| (waiting, before));
            }
            self.loaded = false;
            self.changed = false;
        }
        self.owner = owner;
        self.account = account;
        left
    }
}

fn queue() -> std::sync::MutexGuard<'static, Queue> {
    QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The message a MESSAGE_CREATE brings, to delete in time, when it's this
/// account's own (`me`) and Auto Delete is on: a plain message or a reply,
/// not an ephemeral one nor a call's or a pin's notice, which aren't
/// deleted as messages are.
pub(super) fn waiting_for(data: &Value, me: &str, after_ms: u64, now: u64) -> Option<Waiting> {
    const EPHEMERAL: u64 = 1 << 6;
    if after_ms == 0 || me.is_empty() || data["author"]["id"].as_str() != Some(me) {
        return None;
    }
    if !matches!(data["type"].as_u64(), Some(0 | 19))
        || data["flags"].as_u64().unwrap_or(0) & EPHEMERAL != 0
    {
        return None;
    }
    Some(Waiting {
        channel: data["channel_id"].as_str()?.to_owned(),
        message: data["id"].as_str()?.to_owned(),
        due: now.saturating_add(after_ms),
        tries: 0,
        timed: false,
        rest: after_ms,
    })
}

/// How far back the clock goes, in ms, before it was put back rather than
/// kept in step.
const CLOCK_STEP: u64 = 30_000;

/// Settles again when the messages of `waiting` go that are further off at
/// `now` than they ever were: the clock was put back since, and they'd stay
/// as much longer. Each goes its rest after Discord got it, so never sooner
/// than asked, nor later than that from now. Whether any changed.
fn settle_again(waiting: &mut [Waiting], now: u64) -> bool {
    let mut changed = false;
    for known in waiting {
        let latest = now.saturating_add(known.rest);
        if known.rest == 0 || known.due <= latest.saturating_add(CLOCK_STEP) {
            continue;
        }
        known.due = match crate::message::snowflake_ms(&known.message) {
            0 => latest,
            sent => sent.saturating_add(known.rest).min(latest),
        };
        changed = true;
    }
    changed
}

/// Whether `waiting` still goes, once the kept ones are read: Timed
/// Messages' own always, the rest only with Auto Delete `on` and sent
/// after `since`.
fn still_goes(waiting: &Waiting, on: bool, since: u64) -> bool {
    waiting.timed || (on && crate::message::snowflake_ms(&waiting.message) >= since)
}

/// Takes in a MESSAGE_CREATE, as the session sees it.
pub(super) fn note(data: &Value, me: &str) {
    if chat_window() {
        return;
    }
    // Another account's session than the queue's, ending late.
    if queue()
        .account
        .as_deref()
        .is_some_and(|account| account != me)
    {
        return;
    }
    let now = super::now_ms();
    let timed = take_armed(data, me, now);
    let after = timed.unwrap_or_else(|| AFTER.load(Ordering::Relaxed));
    let Some(mut waiting) = waiting_for(data, me, after, now) else {
        return;
    };
    waiting.timed = timed.is_some();
    let mut queue = queue();
    if !queue
        .waiting
        .iter()
        .any(|known| known.message == waiting.message)
    {
        queue.waiting.push(waiting);
        queue.changed = true;
        drop(queue);
        WAKE.notify_one();
    }
}

/// The messages of `waiting` due by `now`, taken out of it.
pub(super) fn take_due(waiting: &mut Vec<Waiting>, now: u64) -> Vec<Waiting> {
    let (due, later) = std::mem::take(waiting)
        .into_iter()
        .partition(|known| known.due <= now);
    *waiting = later;
    due
}

/// Deletes the messages waiting as they fall due, for as long as the
/// service runs; one at a time, as Discord's limits on deleting allow. Those
/// of the account before, switched away from, go back to its own files: they
/// wait for it, rather than being asked of Discord as this one's.
pub(super) async fn run(api: Arc<Api>) {
    if chat_window() {
        return;
    }
    let owner = Owner::now();
    let account = crate::token::account_id(&api.login());
    let (run, left, switched) = {
        let mut queue = queue();
        let before = queue.account.clone();
        let left = queue.begin(owner, account);
        (queue.run, left, before != queue.account)
    };
    if switched {
        ARMED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }
    if let Some((waiting, owner)) = left {
        let _ = tokio::task::spawn_blocking(move || {
            if crate::cache::waits_for_key() {
                crate::cache::try_key();
            }
            crate::cache::keep_auto_deletes(&waiting, &owner);
        })
        .await;
    }
    let kept = tokio::task::spawn_blocking(crate::cache::auto_deletes)
        .await
        .unwrap_or_default();
    {
        let mut queue = queue();
        if queue.run != run {
            return;
        }
        let on = AFTER.load(Ordering::Relaxed) != 0;
        {
            for waiting in kept {
                if !queue
                    .waiting
                    .iter()
                    .any(|known| known.message == waiting.message)
                {
                    queue.waiting.push(waiting);
                }
            }
            // With Auto Delete off, only Timed Messages' own still go; with
            // it on, none it forgot as it was turned off.
            let since = SINCE.load(Ordering::Relaxed);
            let read = queue.waiting.len();
            queue
                .waiting
                .retain(|waiting| still_goes(waiting, on, since));
            if queue.waiting.len() != read {
                queue.changed = true;
            }
        }
        queue.loaded = true;
    }
    loop {
        let due = {
            let mut queue = queue();
            if queue.run != run {
                // The one that goes on may have waited for this wake.
                WAKE.notify_one();
                return;
            }
            let now = super::now_ms();
            if settle_again(&mut queue.waiting, now) {
                queue.changed = true;
            }
            let due = take_due(&mut queue.waiting, now);
            queue.going.clone_from(&due);
            due
        };
        for mut waiting in due {
            {
                let queue = queue();
                if queue.run != run {
                    WAKE.notify_one();
                    return;
                }
                // Turned off since they fell due: the rest stay.
                if !queue
                    .going
                    .iter()
                    .any(|going| going.message == waiting.message)
                {
                    continue;
                }
            }
            if EDIT_FIRST.load(Ordering::Relaxed) && waiting.tries == 0 {
                // A message that can't be edited still goes.
                if let Err(error) = api
                    .edit(&waiting.channel, &waiting.message, BLANKED, None)
                    .await
                {
                    tracing::debug!(%error, "timeAlog: could not edit a message before deleting it");
                } else {
                    tokio::time::sleep(std::time::Duration::from_millis(EDIT_LEAD_MS)).await;
                }
            }
            let deleted = api.delete(&waiting.channel, &waiting.message).await;
            let mut queue = queue();
            if queue.run != run {
                WAKE.notify_one();
                return;
            }
            queue.going.retain(|going| going.message != waiting.message);
            if let Err(error) = deleted {
                // Only Discord refusing this message counts: no connection,
                // a limit, an outage or a refused login says nothing of it.
                if super::refused_here(&error) {
                    waiting.tries += 1;
                }
                if waiting.tries < TRIES && (AFTER.load(Ordering::Relaxed) != 0 || waiting.timed) {
                    tracing::warn!(%error, "Auto Delete: could not delete a message; trying again later");
                    waiting.due = super::now_ms() + RETRY_MS;
                    waiting.rest = RETRY_MS;
                    queue.waiting.push(waiting);
                } else {
                    tracing::warn!(%error, "Auto Delete: could not delete a message; giving up");
                }
            }
            queue.changed = true;
        }
        save().await;
        let next = queue().waiting.iter().map(|known| known.due).min();
        let wait = next.map(|due| due.saturating_sub(super::now_ms()));
        match wait {
            Some(wait) => {
                tokio::select! {
                    () = tokio::time::sleep(std::time::Duration::from_millis(wait)) => {}
                    () = WAKE.notified() => {}
                }
            }
            None => WAKE.notified().await,
        }
    }
}

/// The files' key came late: what changed without it is written.
pub(crate) fn key_came() {
    WAKE.notify_one();
}

/// Writes the queue to disk when it changed, once its key is there.
async fn save() {
    if crate::cache::waits_for_key() {
        return;
    }
    let (waiting, owner) = {
        let mut queue = queue();
        let Some(owner) = queue.owner.clone().filter(|_| queue.changed) else {
            return;
        };
        queue.changed = false;
        (queue.all(), owner)
    };
    let _ = tokio::task::spawn_blocking(move || {
        crate::cache::keep_auto_deletes(&waiting, &owner);
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_this_accounts_plain_messages_and_replies_wait_while_on() {
        let message = |author: &str, kind: u64, flags: u64| json!({"id": "9", "channel_id": "5", "author": {"id": author}, "type": kind, "flags": flags});
        assert_eq!(
            waiting_for(&message("1", 0, 0), "1", 30_000, 1_000),
            Some(Waiting {
                channel: "5".into(),
                message: "9".into(),
                due: 31_000,
                tries: 0,
                timed: false,
                rest: 30_000
            })
        );
        assert!(
            waiting_for(&message("1", 19, 0), "1", 30_000, 0).is_some(),
            "a reply"
        );
        assert!(
            waiting_for(&message("2", 0, 0), "1", 30_000, 0).is_none(),
            "someone else's"
        );
        assert!(waiting_for(&message("1", 0, 0), "1", 0, 0).is_none(), "off");
        assert!(
            waiting_for(&message("1", 6, 0), "1", 30_000, 0).is_none(),
            "a pin's notice"
        );
        assert!(
            waiting_for(&message("1", 0, 64), "1", 30_000, 0).is_none(),
            "ephemeral"
        );
    }

    /// A timed message held back before it goes (Send Guard, slowmode) came
    /// after its arming had ended, and stayed for good.
    #[test]
    fn a_timed_message_held_back_still_goes_in_time() {
        let held = std::time::Duration::from_secs(600);
        arm_timed("970031", 5_000, held);
        arm_timed("970032", 5_000, std::time::Duration::ZERO);
        let sent =
            |channel: &str, author: &str| json!({"channel_id": channel, "author": {"id": author}});
        let later = super::super::now_ms() + 600_000;
        assert_eq!(
            take_armed(&sent("970031", "2"), "1", later),
            None,
            "someone else's"
        );
        assert_eq!(take_armed(&sent("970031", "1"), "1", later), Some(5_000));
        assert_eq!(take_armed(&sent("970031", "1"), "1", later), None, "once");
        assert_eq!(
            take_armed(&sent("970032", "1"), "1", later),
            None,
            "its message never came"
        );
    }

    /// A chat window queued this account's messages too, by the settings it
    /// opened with.
    #[test]
    fn a_chat_window_queues_nothing() {
        let sent =
            json!({"id": "970041", "channel_id": "970040", "author": {"id": "1"}, "type": 0});
        // Held long, as another test asks what's armed hours from now.
        arm_timed("970040", 600_000, std::time::Duration::from_secs(604_800));
        AS_CHAT_WINDOW.set(true);
        note(&sent, "1");
        AS_CHAT_WINDOW.set(false);
        assert!(
            queue()
                .waiting
                .iter()
                .all(|known| known.message != "970041"),
            "the main window's to delete"
        );
        // Not even looked at: the arming is there still.
        let now = super::super::now_ms();
        assert_eq!(take_armed(&sent, "1", now), Some(600_000));
    }

    /// What a chat window armed and never sent mustn't take the next message
    /// there, nor its end what another window armed.
    #[test]
    fn a_chat_windows_armings_go_with_it() {
        let sent = json!({"channel_id": "970050", "author": {"id": "1"}});
        let now = super::super::now_ms();
        let held = std::time::Duration::from_secs(604_800);
        arm_timed_for(97, "970050", 5_000, held);
        disarm_timed("970050");
        assert_eq!(take_armed(&sent, "1", now), Some(5_000), "not this one's");
        arm_timed_for(97, "970050", 5_000, held);
        arm_timed("970050", 9_000, held);
        disarm_timed_for(97, None);
        assert_eq!(take_armed(&sent, "1", now), Some(9_000));
        assert_eq!(take_armed(&sent, "1", now), None);
    }

    #[test]
    fn a_queue_never_goes_on_with_another_account() {
        let waiting = |message: &str| Waiting {
            channel: "5".into(),
            message: message.into(),
            due: 10,
            tries: 0,
            timed: false,
            rest: 0,
        };
        let one = |session| Some(Owner::of(session, "one"));
        let mut queue = Queue::new();
        assert!(queue.begin(one(1), None).is_none());
        queue.loaded = true;
        queue.changed = true;
        queue.waiting = vec![waiting("b")];
        queue.going = vec![waiting("a")];
        // The same login connects again: what was being deleted waits again.
        assert!(queue.begin(one(2), None).is_none());
        assert_eq!(queue.waiting, [waiting("a"), waiting("b")]);
        assert!(queue.going.is_empty() && queue.loaded);
        let (left, owner) = queue
            .begin(Some(Owner::of(3, "two")), Some("2".into()))
            .expect("what wasn't written");
        assert_eq!(left, [waiting("a"), waiting("b")]);
        assert!(owner.same_login(&Owner::of(9, "one")));
        assert!(queue.waiting.is_empty() && !queue.loaded && !queue.changed);
        // Its login refreshed, it's the same account.
        queue.waiting = vec![waiting("c")];
        let refreshed = Some(Owner::of(4, "two again"));
        assert!(queue.begin(refreshed, Some("2".into())).is_none());
        assert_eq!(queue.waiting, [waiting("c")]);
        assert_eq!(queue.run, 4);
    }

    /// Turned off while its account wasn't connected and on again later, it
    /// deleted what it had forgotten: the queue on disk still had it.
    #[test]
    fn those_sent_before_it_was_turned_on_again_stay() {
        let since = crate::message::DISCORD_EPOCH_MS + 1_000_000;
        let sent = |at: u64, timed: bool| Waiting {
            channel: "5".into(),
            message: crate::message::snowflake_at(at).to_string(),
            due: 10,
            tries: 0,
            timed,
            rest: 0,
        };
        let (before, after) = (since - 1_000, since + 1_000);
        assert!(!still_goes(&sent(before, false), true, since));
        assert!(still_goes(&sent(after, false), true, since));
        assert!(still_goes(&sent(before, true), true, since), "timed");
        assert!(still_goes(&sent(before, false), true, 0), "not known");
        assert!(!still_goes(&sent(after, false), false, since), "off");
        assert!(still_goes(&sent(after, true), false, since));
    }

    /// Sent with the clock two hours ahead, which was then set right, a
    /// message stayed two hours too long.
    #[test]
    fn a_clock_put_back_keeps_no_message_longer() {
        let sent = crate::message::DISCORD_EPOCH_MS + 1_000_000_000;
        let (ahead, rest) = (7_200_000, 300_000);
        let message = |noted: u64, rest: u64| Waiting {
            channel: "5".into(),
            message: crate::message::snowflake_at(sent).to_string(),
            due: noted + 300_000,
            tries: 0,
            timed: false,
            rest,
        };
        let settled = |noted: u64, rest: u64, now: u64| {
            let mut waiting = [message(noted, rest)];
            let changed = settle_again(&mut waiting, now);
            (changed, waiting[0].due)
        };
        // Still ahead, or a clock kept in step: nothing to settle.
        let due = sent + ahead + rest;
        assert_eq!(settled(sent + ahead, rest, sent + ahead), (false, due));
        let step = sent + ahead - CLOCK_STEP;
        assert_eq!(settled(sent + ahead, rest, step), (false, due));
        // Set right: five minutes after it was sent, no sooner.
        assert_eq!(
            settled(sent + ahead, rest, sent + 60_000),
            (true, sent + rest)
        );
        // Put back too far: five minutes from now at most.
        let behind = sent - ahead;
        assert_eq!(settled(sent, rest, behind), (true, behind + rest));
        // One kept from before its rest was stays as it was.
        assert_eq!(settled(sent + ahead, 0, sent), (false, due));
        let kept = r#"{"channel":"5","message":"9","due":10}"#;
        assert_eq!(serde_json::from_str::<Waiting>(kept).unwrap().rest, 0);
    }

    #[test]
    fn those_due_are_taken_and_the_rest_wait() {
        let waiting = |message: &str, due: u64| Waiting {
            channel: "5".into(),
            message: message.into(),
            due,
            tries: 0,
            timed: false,
            rest: 0,
        };
        let mut queue = vec![waiting("a", 10), waiting("b", 30), waiting("c", 20)];
        let due = take_due(&mut queue, 20);
        assert_eq!(due, [waiting("a", 10), waiting("c", 20)]);
        assert_eq!(queue, [waiting("b", 30)]);
    }
}
