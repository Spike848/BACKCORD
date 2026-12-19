//! Acknowledging reads on Discord: reads within a second go together, as
//! one acknowledgement for a single channel or one bulk acknowledgement for
//! several, such as a whole server marked read.

use std::{
    collections::{HashMap, HashSet},
    pin::Pin,
    sync::{Arc, Mutex},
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
}

impl ReadAcks {
    pub(super) fn new(api: Arc<Api>) -> Self {
        Self {
            api,
            waiting: HashMap::new(),
            at: Box::pin(tokio::time::sleep(ACK_DELAY)),
            sending: Arc::new(tokio::sync::Mutex::new(())),
            withdrawn: Arc::default(),
        }
    }

    /// Acknowledges `message` in `channel` with the next batch.
    pub(super) fn read(&mut self, channel: String, message: String) {
        if self.waiting.is_empty() {
            self.at.as_mut().reset(Instant::now() + ACK_DELAY);
        }
        lock(&self.withdrawn).remove(&channel);
        self.waiting.insert(channel, message);
    }

    /// Drops a read of `channel` still waiting or in a batch not yet sent,
    /// as one marked unread since.
    pub(super) fn forget(&mut self, channel: &str) {
        self.waiting.remove(channel);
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
            runtime.spawn(async move {
                if let Err(error) = api.ack(&channel, &message).await {
                    tracing::warn!(%error, "could not mark a Discord channel read");
                }
            });
            return;
        }
        // Many channels at once, such as everything marked read, go one
        // batch after another, each sent again until Discord takes it:
        // sent together, Discord limits them and turns some down.
        let (api, sending) = (self.api.clone(), self.sending.clone());
        let withdrawn = self.withdrawn.clone();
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
                    match api.ack_bulk(&batch).await {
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
