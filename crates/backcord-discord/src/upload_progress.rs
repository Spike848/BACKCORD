//! How far a message's files have gone, which BACKCORD shows under the
//! message as Discord's client does: "Processing (2/5)..." while Discord is
//! asked where each file goes, then the share of their bytes sent.

use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    task::{Context, Poll},
    time::Duration,
};

use bytes::Bytes;
use http_body::{Frame, SizeHint};

/// How much of a file goes to the connection at a time, so the count
/// follows the upload.
const CHUNK: usize = 64 * 1024;
/// An upload whose connection takes no bytes for this long has stalled: long
/// enough for a slow line to take one more [`CHUNK`].
pub(crate) const STALL: Duration = Duration::from_secs(90);
/// Once the connection has them all, how long the last of them may take to
/// go, and the storage to answer.
pub(crate) const ANSWER: Duration = Duration::from_secs(5 * 60);

/// A message's files on their way, counted as they go; shared between the
/// uploads and whoever shows them.
#[derive(Debug, Default)]
pub struct Progress {
    /// How many files there are, and how many Discord gave a place.
    files: AtomicU64,
    prepared: AtomicU64,
    /// Bytes handed to the connection, of how many.
    sent: AtomicU64,
    total: AtomicU64,
}

/// Where a message's files are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Discord is being asked where they go: how many it answered for.
    Processing { prepared: u32, total: u32 },
    /// Their bytes are going: how many hundredths of them went.
    Uploading { percent: u8 },
}

impl Progress {
    /// A message of `files` files.
    pub fn new(files: usize) -> Self {
        let progress = Self::default();
        progress.files.store(files as u64, Relaxed);
        progress
    }

    /// The files go again from the start: what the time before counted would
    /// have them done as they begin.
    pub fn restart(&self) {
        for count in [&self.prepared, &self.sent, &self.total] {
            count.store(0, Relaxed);
        }
    }

    /// Discord gave a file of `bytes` its place.
    pub fn prepared(&self, bytes: u64) {
        self.total.fetch_add(bytes, Relaxed);
        self.prepared.fetch_add(1, Relaxed);
    }

    pub fn stage(&self) -> Stage {
        let (files, prepared) = (self.files.load(Relaxed), self.prepared.load(Relaxed));
        if prepared < files {
            return Stage::Processing {
                prepared: u32::try_from(prepared).unwrap_or(u32::MAX),
                total: u32::try_from(files).unwrap_or(u32::MAX),
            };
        }
        let total = self.total.load(Relaxed).max(1);
        let sent = self.sent.load(Relaxed).min(total);
        Stage::Uploading {
            percent: u8::try_from(sent * 100 / total).unwrap_or(100),
        }
    }
}

/// A file's bytes as a request's body, counted into `progress` as the
/// connection takes them.
pub(crate) struct Counted {
    data: Bytes,
    at: usize,
    progress: Option<Arc<Progress>>,
    /// How many of its bytes the connection took, for [`stalled`].
    given: Arc<AtomicU64>,
}

impl Counted {
    pub(crate) fn new(data: Vec<u8>, progress: Option<Arc<Progress>>) -> Self {
        Self {
            data: Bytes::from(data),
            at: 0,
            progress,
            given: Arc::default(),
        }
    }

    pub(crate) fn given(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.given)
    }
}

/// Returns once a body of `length` bytes, of which the connection took
/// `given`, has stood still for `stall`, or for `answer` once it took them all.
pub(crate) async fn stalled(given: Arc<AtomicU64>, length: u64, stall: Duration, answer: Duration) {
    let mut last = given.load(Relaxed);
    loop {
        tokio::time::sleep(if last >= length { answer } else { stall }).await;
        let now = given.load(Relaxed);
        if now == last {
            return;
        }
        last = now;
    }
}

impl http_body::Body for Counted {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        if this.at >= this.data.len() {
            return Poll::Ready(None);
        }
        let end = (this.at + CHUNK).min(this.data.len());
        let chunk = this.data.slice(this.at..end);
        this.at = end;
        this.given.store(end as u64, Relaxed);
        if let Some(progress) = &this.progress {
            progress.sent.fetch_add(chunk.len() as u64, Relaxed);
        }
        Poll::Ready(Some(Ok(Frame::data(chunk))))
    }

    fn is_end_stream(&self) -> bool {
        self.at >= self.data.len()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact((self.data.len() - self.at) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processing_then_the_share_of_bytes_sent() {
        let progress = Arc::new(Progress::new(2));
        assert_eq!(
            progress.stage(),
            Stage::Processing {
                prepared: 0,
                total: 2
            }
        );
        progress.prepared(100_000);
        progress.prepared(100_000);
        assert_eq!(progress.stage(), Stage::Uploading { percent: 0 });
        let mut body = Counted::new(vec![0; 100_000], Some(Arc::clone(&progress)));
        let waker = std::task::Waker::noop();
        let mut cx = Context::from_waker(waker);
        let first = http_body::Body::poll_frame(Pin::new(&mut body), &mut cx);
        assert!(matches!(first, Poll::Ready(Some(Ok(_)))));
        assert_eq!(progress.stage(), Stage::Uploading { percent: 32 });
        assert_eq!(body.given().load(Relaxed), CHUNK as u64);
    }

    #[tokio::test]
    async fn an_upload_stalls_only_while_no_bytes_go() {
        let (short, long) = (Duration::from_millis(20), Duration::from_secs(600));
        let wait = Duration::from_secs(10);
        let given = Arc::new(AtomicU64::new(5));
        tokio::time::timeout(wait, stalled(Arc::clone(&given), 10, short, long))
            .await
            .expect("standing still short of its end");
        // All taken: the answer has longer.
        given.store(10, Relaxed);
        assert!(
            tokio::time::timeout(short * 5, stalled(given, 10, short, long))
                .await
                .is_err()
        );
    }
}
