//! Acknowledging reads on Discord: reads within a second go together, as
//! one acknowledgement for a single channel or one bulk acknowledgement for
//! several, such as a whole server marked read.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{Arc, LazyLock, Mutex},
};

use tokio::time::{Duration, Instant, Sleep};

use crate::api::{ACK_BULK_LIMIT, Api};

/// Reads within this long go to Discord as one acknowledgement per channel.
const ACK_DELAY: Duration = Duration::from_secs(1);
/// How many times a bulk acknowledgement Discord turned down is sent
/// again, waiting longer each time, and the pause between batches.
const ACK_TRIES: u32 = 5;
const ACK_RETRY: Duration = Duration::from_secs(2);
const ACK_GAP: Duration = Duration::from_millis(300);
/// The most channels whose reads [`UnsentReads`] keeps.
const UNSENT: usize = 1000;

/// The reads acknowledged, alone or in bulk, whose request hasn't ended, by
/// channel: a newer read, or a mark-unread, takes its channel's out, so an
/// older one queued or sent again doesn't overtake it. Shared by the
/// sessions: one that ends with its connection leaves its last reads to be
/// sent again.
static GOING: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

pub(super) struct ReadAcks {
    api: Arc<Api>,
    /// The newest read message per channel, waiting to be acknowledged.
    waiting: HashMap<String, String>,
    at: Pin<Box<Sleep>>,
    /// Held while batches go, so one flush's batches don't race the next's
    /// into Discord's rate limit.
    sending: Arc<tokio::sync::Mutex<()>>,
    /// Where the reads stay until Discord answers them.
    unsent: UnsentReads,
}

impl ReadAcks {
    pub(super) fn new(api: Arc<Api>, unsent: UnsentReads) -> Self {
        Self {
            api,
            waiting: HashMap::new(),
            at: Box::pin(tokio::time::sleep(ACK_DELAY)),
            sending: Arc::new(tokio::sync::Mutex::new(())),
            unsent,
        }
    }

    /// Acknowledges `message` in `channel` with the next batch.
    pub(super) fn read(&mut self, channel: String, message: String) {
        if self.waiting.is_empty() {
            self.at.as_mut().reset(Instant::now() + ACK_DELAY);
        }
        lock(&GOING).remove(&channel);
        self.waiting.insert(channel, message);
    }

    /// Drops a read of `channel` still waiting or in a batch not yet sent,
    /// as one marked unread since.
    pub(super) fn forget(&mut self, channel: &str) {
        self.waiting.remove(channel);
        lock(&GOING).remove(channel);
    }

    pub(super) fn waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Sends the batch once it's due.
    pub(super) async fn send_when_due(&mut self) {
        self.at.as_mut().await;
        self.send();
    }

    /// Sends what waits now, on the runtime it runs on; none outside one.
    fn send(&mut self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let reads: Vec<(String, String)> = self.waiting.drain().collect();
        if reads.is_empty() {
            return;
        }
        if let [(channel, message)] = reads.as_slice() {
            let (api, channel, message) = (self.api.clone(), channel.clone(), message.clone());
            let unsent = self.unsent.clone();
            lock(&GOING).insert(channel.clone(), message.clone());
            runtime.spawn(async move {
                let sent = ack_alone(&api, &channel, &message, ACK_RETRY).await;
                let answered = answered(&sent);
                if let Err(error) = sent {
                    tracing::warn!(%error, "could not mark a Discord channel read");
                }
                let mut going = lock(&GOING);
                if going.get(&channel) == Some(&message) {
                    going.remove(&channel);
                    // One taken out may not have gone: what took it out
                    // answers for it.
                    if answered {
                        unsent.settle(&channel, &message);
                    }
                }
            });
            return;
        }
        // Many channels at once, such as everything marked read, go one
        // batch after another, each sent again until Discord takes it:
        // sent together, Discord limits them and turns some down.
        let (api, sending) = (self.api.clone(), self.sending.clone());
        let unsent = self.unsent.clone();
        lock(&GOING).extend(reads.iter().cloned());
        runtime.spawn(async move {
            let _turn = sending.lock().await;
            for (index, batch) in reads.chunks(ACK_BULK_LIMIT).enumerate() {
                if index > 0 {
                    tokio::time::sleep(ACK_GAP).await;
                }
                for tries in 1..=ACK_TRIES {
                    let batch = still_going(batch);
                    if batch.is_empty() {
                        break;
                    }
                    let sent = api.ack_bulk(&batch).await;
                    // A refusal stands once it isn't sent again.
                    if answered(&sent) && (sent.is_ok() || tries == ACK_TRIES) {
                        for (channel, message) in &batch {
                            unsent.settle(channel, message);
                        }
                    }
                    match sent {
                        Ok(()) => break,
                        Err(error) if tries == ACK_TRIES => {
                            tracing::warn!(%error, "could not mark Discord channels read");
                        }
                        Err(_) => tokio::time::sleep(ACK_RETRY * tries).await,
                    }
                }
                let mut going = lock(&GOING);
                for (channel, message) in batch {
                    if going.get(channel) == Some(message) {
                        going.remove(channel);
                    }
                }
            }
        });
    }
}

/// Those of `reads` that nothing newer took out of [`GOING`].
fn still_going(reads: &[(String, String)]) -> Vec<(String, String)> {
    let going = lock(&GOING);
    let still = reads
        .iter()
        .filter(|(channel, message)| going.get(channel) == Some(message));
    still.cloned().collect()
}

/// The reads Discord hasn't answered yet, for the session to acknowledge once
/// it resumes, or the next one once it connects: the network is often gone
/// for longer than a read is sent again.
#[derive(Clone, Default)]
pub(super) struct UnsentReads(Arc<Mutex<Unsent>>);

#[derive(Default)]
struct Unsent {
    /// Whose reads they are: they never go with another account's login.
    account: String,
    /// The server and the newest message read, by channel.
    reads: HashMap<String, (String, String)>,
    /// The channels marked unread: the last message read of each, and the
    /// mentions after it.
    unread: HashMap<String, (u64, u64)>,
}

impl Unsent {
    /// Makes them `account`'s, without what's held of another's.
    fn of(&mut self, account: &str) {
        if self.account != account {
            *self = Self {
                account: account.to_owned(),
                ..Self::default()
            };
        }
    }
}

impl UnsentReads {
    /// Holds a read of `channel` up to `message`, for whoever sends it; an
    /// older one waiting to be sent again goes no more.
    pub(super) fn hold(&self, account: &str, guild: &str, channel: &str, message: &str) {
        lock(&GOING).remove(channel);
        let mut unsent = lock(&self.0);
        unsent.of(account);
        unsent.unread.remove(channel);
        if unsent.reads.len() < UNSENT || unsent.reads.contains_key(channel) {
            unsent
                .reads
                .insert(channel.to_owned(), (guild.to_owned(), message.to_owned()));
        }
    }

    /// Holds that `channel` was marked unread after `last`, with `mentions`
    /// after it, in place of a read of it.
    pub(super) fn hold_unread(&self, account: &str, channel: &str, last: u64, mentions: u64) {
        lock(&GOING).remove(channel);
        let mut unsent = lock(&self.0);
        unsent.of(account);
        unsent.reads.remove(channel);
        if unsent.unread.len() < UNSENT || unsent.unread.contains_key(channel) {
            unsent.unread.insert(channel.to_owned(), (last, mentions));
        }
    }

    /// The channels marked unread that Discord hasn't answered for, each with
    /// the last message read and the mentions after it; none of another
    /// account's.
    pub(super) fn marked_unread(&self, account: &str) -> Vec<(String, u64, u64)> {
        let unsent = lock(&self.0);
        if unsent.account != account {
            return vec![];
        }
        unsent
            .unread
            .iter()
            .map(|(channel, (last, mentions))| (channel.clone(), *last, *mentions))
            .collect()
    }

    /// Tells Discord `channel` is marked unread, as [`Self::hold_unread`]
    /// holds it, once more after a moment when the network failed. It's held
    /// until Discord answers, even with a refusal, and goes no more once
    /// it was read or marked anew.
    pub(super) async fn send_unread(&self, api: &Api, channel: &str) {
        self.send_unread_after(api, channel, ACK_RETRY).await;
    }

    async fn send_unread_after(&self, api: &Api, channel: &str, wait: Duration) {
        let held = || lock(&self.0).unread.get(channel).copied();
        let Some(mark) = held() else {
            return;
        };
        for again in [false, true] {
            if again {
                tokio::time::sleep(wait).await;
            }
            if held() != Some(mark) {
                return;
            }
            let (last, mentions) = mark;
            let marked = api.ack_manual(channel, &last.to_string(), mentions).await;
            let answered = answered(&marked);
            if let Err(error) = marked {
                tracing::warn!(%error, "could not mark a Discord channel unread");
            }
            if answered {
                let mut unsent = lock(&self.0);
                if unsent.unread.get(channel) == Some(&mark) {
                    unsent.unread.remove(channel);
                }
                return;
            }
        }
    }

    /// Drops `channel`'s, as one marked unread elsewhere since.
    pub(super) fn forget(&self, channel: &str) {
        lock(&GOING).remove(channel);
        let mut unsent = lock(&self.0);
        unsent.reads.remove(channel);
        unsent.unread.remove(channel);
    }

    /// Takes all the reads, by server, channel and message; none of another
    /// account's.
    pub(super) fn take(&self, account: &str) -> Vec<(String, String, String)> {
        let mut unsent = lock(&self.0);
        if unsent.account != account {
            *unsent = Unsent::default();
            return vec![];
        }
        std::mem::take(&mut unsent.reads)
            .into_iter()
            .map(|(channel, (guild, message))| (guild, channel, message))
            .collect()
    }

    /// Acknowledges `message` in `channel` now, and holds it no longer
    /// once Discord answered, even with a refusal, which stands.
    pub(super) async fn send(&self, api: &Api, channel: &str, message: &str) -> anyhow::Result<()> {
        let sent = api.ack(channel, message).await;
        if answered(&sent) {
            self.settle(channel, message);
        }
        sent
    }

    /// Holds `message` in `channel` no longer, as Discord answered it; a
    /// newer read there stays held.
    fn settle(&self, channel: &str, message: &str) {
        let mut unsent = lock(&self.0);
        if unsent
            .reads
            .get(channel)
            .is_some_and(|(_, held)| held == message)
        {
            unsent.reads.remove(channel);
        }
    }
}

/// Whether Discord answered, even with a refusal, rather than the network
/// failing.
fn answered(sent: &anyhow::Result<()>) -> bool {
    match sent {
        Ok(()) => true,
        Err(error) => error.downcast_ref::<reqwest::Error>().is_none(),
    }
}

/// Acknowledges `message` in `channel`, once more after `wait` when the
/// network failed, unless the channel's was taken out of [`GOING`] meanwhile.
async fn ack_alone(api: &Api, channel: &str, message: &str, wait: Duration) -> anyhow::Result<()> {
    let Err(error) = api.ack(channel, message).await else {
        return Ok(());
    };
    // Discord's refusal stands.
    if error.downcast_ref::<reqwest::Error>().is_none() {
        return Err(error);
    }
    tokio::time::sleep(wait).await;
    let current = lock(&GOING)
        .get(channel)
        .is_some_and(|newest| newest == message);
    if !current {
        return Ok(());
    }
    api.ack(channel, message).await
}

/// A session that ends (a dropped connection, the app closing) sends the
/// reads still waiting their second, so they reach Discord and the
/// account's other devices rather than staying read here alone.
impl Drop for ReadAcks {
    fn drop(&mut self) {
        self.send();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// A server that drops the first request without an answer and takes
    /// the rest, counting them.
    async fn flaky() -> (Api, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut read = vec![];
                // The body ends with its JSON's brace.
                while !read.ends_with(b"}") {
                    let mut chunk = [0; 4096];
                    let got = socket.read(&mut chunk).await.unwrap();
                    assert!(got > 0, "the request was cut short");
                    read.extend_from_slice(&chunk[..got]);
                }
                if count.fetch_add(1, Ordering::Relaxed) > 0 {
                    socket
                        .write_all(
                            b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}",
                        )
                        .await
                        .unwrap();
                }
            }
        });
        let mut api = Api::anonymous().unwrap();
        api.base = format!("http://{address}/api/v9");
        (api, asked)
    }

    #[tokio::test]
    async fn a_read_the_network_lost_goes_once_more() {
        let (api, asked) = flaky().await;
        lock(&GOING).insert("lost".into(), "5".into());
        ack_alone(&api, "lost", "5", Duration::from_millis(1))
            .await
            .unwrap();
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn a_read_is_held_until_discord_answers() {
        let (api, _) = flaky().await;
        let unsent = UnsentReads::default();
        unsent.hold("7", "10", "11", "5");
        assert!(unsent.send(&api, "11", "5").await.is_err());
        let held = ("10".to_owned(), "11".to_owned(), "5".to_owned());
        assert_eq!(unsent.take("7"), [held]);
        unsent.hold("7", "10", "11", "5");
        unsent.send(&api, "11", "5").await.unwrap();
        assert!(unsent.take("7").is_empty());
    }

    /// Mark Unread went once: with the network gone it was lost, and READY
    /// had the channel read again.
    #[tokio::test]
    async fn a_mark_unread_is_held_until_discord_answers() {
        let brief = Duration::from_millis(1);
        let (api, asked) = flaky().await;
        let unsent = UnsentReads::default();
        unsent.hold("7", "10", "11", "9");
        unsent.hold_unread("7", "11", 5, 2);
        assert!(unsent.take("7").is_empty(), "no read of it goes after");
        assert_eq!(unsent.marked_unread("7"), [("11".to_owned(), 5, 2)]);
        assert!(unsent.marked_unread("8").is_empty(), "another account");
        unsent.send_unread_after(&api, "11", brief).await;
        assert_eq!(asked.load(Ordering::Relaxed), 2, "lost, then answered");
        assert!(unsent.marked_unread("7").is_empty());

        // With no server at all, it stays for the next connection.
        let mut away = Api::anonymous().unwrap();
        away.base = "http://127.0.0.1:1/api/v9".into();
        unsent.hold_unread("7", "11", 5, 2);
        unsent.send_unread_after(&away, "11", brief).await;
        assert_eq!(unsent.marked_unread("7").len(), 1);
        // Read since, it goes no more.
        unsent.hold("7", "10", "11", "9");
        unsent.send_unread_after(&api, "11", brief).await;
        assert_eq!(asked.load(Ordering::Relaxed), 2);
        assert_eq!(unsent.take("7").len(), 1);
    }

    /// A session's own reads are held too: one Discord answered would go
    /// again with every resume.
    #[tokio::test]
    async fn an_answered_read_is_held_no_longer() {
        let (api, asked) = flaky().await;
        // Past the request it drops.
        asked.store(1, Ordering::Relaxed);
        let unsent = UnsentReads::default();
        let mut acks = ReadAcks::new(Arc::new(api), unsent.clone());
        for channels in [vec!["alone"], vec!["bulk", "too"]] {
            for channel in channels {
                unsent.hold("7", "10", channel, "5");
                acks.read(channel.to_owned(), "5".to_owned());
            }
            acks.send();
            let settled = async {
                while !lock(&unsent.0).reads.is_empty() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(10), settled)
                .await
                .unwrap();
        }
        assert_eq!(asked.load(Ordering::Relaxed), 3, "one alone, one bulk");
    }

    /// A bulk read Discord turned down, sent again after a newer read of one
    /// of its channels, moved that channel's mark back.
    #[tokio::test]
    async fn a_bulk_read_sent_again_leaves_out_what_was_read_since() {
        let read = |channel: &str, message: &str| (channel.to_owned(), message.to_owned());
        let mut away = Api::anonymous().unwrap();
        away.base = "http://127.0.0.1:1/api/v9".into();
        let away = Arc::new(away);
        let unsent = UnsentReads::default();
        let channels = ["bulk-a", "bulk-b", "bulk-c", "bulk-d"];
        let batch = channels.map(|channel| read(channel, "5"));
        let mut acks = ReadAcks::new(away.clone(), unsent.clone());
        for (channel, message) in batch.clone() {
            acks.read(channel, message);
        }
        acks.send();
        assert_eq!(still_going(&batch), batch);
        // Read on, by this session, by the next and offline.
        acks.read("bulk-a".into(), "6".into());
        ReadAcks::new(away, unsent.clone()).read("bulk-b".into(), "6".into());
        unsent.hold("7", "10", "bulk-c", "6");
        assert_eq!(still_going(&batch), [read("bulk-d", "5")]);
        unsent.hold_unread("7", "bulk-d", 4, 0);
        assert!(still_going(&batch).is_empty());
    }

    #[test]
    fn held_reads_are_one_accounts_and_capped() {
        let unsent = UnsentReads::default();
        unsent.hold("7", "10", "11", "5");
        assert!(unsent.take("8").is_empty(), "another account");
        assert!(unsent.take("7").is_empty(), "dropped by then");
        unsent.hold("7", "10", "11", "5");
        unsent.hold("8", "10", "12", "6");
        unsent.forget("12");
        assert!(unsent.take("8").is_empty(), "marked unread since");
        for channel in 0..=UNSENT {
            unsent.hold("7", "10", &channel.to_string(), "5");
        }
        assert_eq!(unsent.take("7").len(), UNSENT);
    }

    #[tokio::test]
    async fn an_older_read_doesnt_overtake_a_newer() {
        let (api, asked) = flaky().await;
        lock(&GOING).insert("newer".into(), "6".into());
        ack_alone(&api, "newer", "5", Duration::from_millis(1))
            .await
            .unwrap();
        assert_eq!(asked.load(Ordering::Relaxed), 1);
    }
}
