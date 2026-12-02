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
};

use bytes::Bytes;
use http_body::{Frame, SizeHint};

/// How much of a file goes to the connection at a time, so the count
/// follows the upload.
const CHUNK: usize = 64 * 1024;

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
}

impl Counted {
    pub(crate) fn new(data: Vec<u8>, progress: Option<Arc<Progress>>) -> Self {
        Self {
            data: Bytes::from(data),
            at: 0,
            progress,
        }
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
    }
}
