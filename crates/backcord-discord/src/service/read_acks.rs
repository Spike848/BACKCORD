//! Acknowledging reads on Discord: reads within a second go together, as
//! one acknowledgement for a single channel or one bulk acknowledgement for
//! several, such as a whole server marked read.

use std::{
    collections::{HashMap, HashSet},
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

/// The reads acknowledged on their own whose request hasn't ended, by
/// channel: a newer read, or a mark-unread, takes its channel's out, so an
/// older one sent again doesn't overtake it. Shared by the sessions: one
/// that ends with its connection leaves its last read to be sent again.
static ALONE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

pub(super) struct ReadAcks {
    api: Arc<Api>,
    /// The newest read message per channel, waiting to be acknowledged.
    waiting: HashMap<String, String>,
    at: Pin<Box<Sleep>>,
    /// Held while batches go, so one flush's batches don't race the next's
    /// into Discord's rate limit.
    sending: Arc<tokio::sync::Mutex<()>>,
    /// Channels marked unread since they were read: batches still queued or
    /// sent again leave them out, so an older read doesn't overtake it.
    withdrawn: Arc<Mutex<HashSet<String>>>,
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
            withdrawn: Arc::default(),
            unsent,
        }
    }

    /// Acknowledges `message` in `channel` with the next batch.
    pub(super) fn read(&mut self, channel: String, message: String) {
        if self.waiting.is_empty() {
            self.at.as_mut().reset(Instant::now() + ACK_DELAY);
        }
        lock(&self.withdrawn).remove(&channel);
        lock(&ALONE).remove(&channel);
        self.waiting.insert(channel, message);
    }

    /// Drops a read of `channel` still waiting or in a batch not yet sent,
    /// as one marked unread since.
    pub(super) fn forget(&mut self, channel: &str) {
        self.waiting.remove(channel);
        lock(&ALONE).remove(channel);
        lock(&self.withdrawn).insert(channel.to_owned());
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
            lock(&ALONE).insert(channel.clone(), message.clone());
            runtime.spawn(async move {
                let sent = ack_alone(&api, &channel, &message, ACK_RETRY).await;
                let answered = answered(&sent);
                if let Err(error) = sent {
                    tracing::warn!(%error, "could not mark a Discord channel read");
                }
                let mut alone = lock(&ALONE);
                if alone.get(&channel) == Some(&message) {
                    alone.remove(&channel);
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
        let (withdrawn, unsent) = (self.withdrawn.clone(), self.unsent.clone());
        runtime.spawn(async move {
            let _turn = sending.lock().await;
            for (index, batch) in reads.chunks(ACK_BULK_LIMIT).enumerate() {
                if index > 0 {
                    tokio::time::sleep(ACK_GAP).await;
                }
                for tries in 1..=ACK_TRIES {
                    let batch: Vec<(String, String)> = {
                        let withdrawn = lock(&withdrawn);
                        batch
                            .iter()
                            .filter(|(channel, _)| !withdrawn.contains(channel))
                            .cloned()
                            .collect()
                    };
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
            }
        });
    }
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
}

impl UnsentReads {
    pub(super) fn hold(&self, account: &str, guild: &str, channel: &str, message: &str) {
        let mut unsent = lock(&self.0);
        if unsent.account != account {
            account.clone_into(&mut unsent.account);
            unsent.reads.clear();
        }
        if unsent.reads.len() < UNSENT || unsent.reads.contains_key(channel) {
            unsent
                .reads
                .insert(channel.to_owned(), (guild.to_owned(), message.to_owned()));
        }
    }

    /// Drops `channel`'s, as one marked unread since.
    pub(super) fn forget(&self, channel: &str) {
        lock(&self.0).reads.remove(channel);
    }

    /// Takes them all, by server, channel and message; none of another
    /// account's.
    pub(super) fn take(&self, account: &str) -> Vec<(String, String, String)> {
        let unsent = std::mem::take(&mut *lock(&self.0));
        if unsent.account != account {
            return vec![];
        }
        unsent
            .reads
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
/// network failed, unless the channel's was taken out of [`ALONE`] meanwhile.
async fn ack_alone(api: &Api, channel: &str, message: &str, wait: Duration) -> anyhow::Result<()> {
    let Err(error) = api.ack(channel, message).await else {
        return Ok(());
    };
    // Discord's refusal stands.
    if error.downcast_ref::<reqwest::Error>().is_none() {
        return Err(error);
    }
    tokio::time::sleep(wait).await;
    let current = lock(&ALONE)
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
        lock(&ALONE).insert("lost".into(), "5".into());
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
        lock(&ALONE).insert("newer".into(), "6".into());
        ack_alone(&api, "newer", "5", Duration::from_millis(1))
            .await
            .unwrap();
        assert_eq!(asked.load(Ordering::Relaxed), 1);
    }
}
