//! How far a message's files have gone, which BACKCORD shows under the
//! message as Discord's client does: "Processing (2/5)..." while Discord is
//! asked where each file goes, then the share of their bytes sent.

use std::{
    fs::File,
    io,
    path::Path,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    task::{Context, Poll, ready},
    time::Duration,
};

use bytes::Bytes;
use http_body::{Frame, SizeHint};

/// How much of a file goes to the connection at a time, so the count
/// follows the upload.
const CHUNK: usize = 64 * 1024;
/// How much of a file is read from the disk at a time, off the
/// connection's thread.
const PIECE: usize = 1024 * 1024;
/// A file no larger than this is read whole as its message goes: a
/// screenshot, say, whatever happens to its file meanwhile.
const HELD_WHOLE: u64 = 4 * 1024 * 1024;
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

    /// A file of `bytes` went in an earlier try of the message, and counts as
    /// gone in this one.
    pub(crate) fn kept(&self, bytes: u64) {
        self.prepared(bytes);
        self.sent.fetch_add(bytes, Relaxed);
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

/// A file's contents on their way out.
#[derive(Clone, Debug)]
pub enum Contents {
    /// In memory: a small file's, or what was made of one as it goes.
    Held(Bytes),
    /// Read from the file a [`PIECE`] at a time as the connection takes
    /// them, and how long it was as it was opened, which is what goes. A
    /// message may carry ten files of 500 MB.
    OnDisk(Arc<File>, u64),
}

impl Default for Contents {
    fn default() -> Self {
        Self::Held(Bytes::new())
    }
}

impl From<Vec<u8>> for Contents {
    fn from(data: Vec<u8>) -> Self {
        Self::Held(data.into())
    }
}

impl Contents {
    /// The file at `path`: open until it went, so one deleted or moved
    /// meanwhile goes all the same. It reads the disk.
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        if length > HELD_WHOLE {
            return Ok(Self::OnDisk(Arc::new(file), length));
        }
        let mut data = Vec::with_capacity(length as usize);
        io::copy(&mut file, &mut data)?;
        Ok(data.into())
    }

    /// How many bytes go.
    pub fn length(&self) -> u64 {
        match self {
            Self::Held(data) => data.len() as u64,
            Self::OnDisk(_, length) => *length,
        }
    }
}

/// The `length` bytes of `file` from `at` on; an error when it has fewer.
fn read_piece(file: &File, at: u64, length: usize) -> io::Result<Bytes> {
    let mut piece = vec![0; length];
    let mut read = 0;
    while read < length {
        let (rest, from) = (&mut piece[read..], at + read as u64);
        #[cfg(windows)]
        let more = std::os::windows::fs::FileExt::seek_read(file, rest, from);
        #[cfg(unix)]
        let more = std::os::unix::fs::FileExt::read_at(file, rest, from);
        match more {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(more) => read += more,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(piece.into())
}

/// A file's bytes as a request's body, counted into `progress` as the
/// connection takes them.
pub(crate) struct Counted {
    contents: Contents,
    /// How many bytes the connection took.
    at: u64,
    /// Read from the disk and not taken yet, and what's being read.
    piece: Bytes,
    reading: Option<tokio::task::JoinHandle<io::Result<Bytes>>>,
    progress: Option<Arc<Progress>>,
    /// How many of its bytes the connection took, for [`stalled`].
    given: Arc<AtomicU64>,
}

impl Counted {
    pub(crate) fn new(contents: Contents, progress: Option<Arc<Progress>>) -> Self {
        Self {
            contents,
            at: 0,
            piece: Bytes::new(),
            reading: None,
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
    type Error = io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        let (at, length) = (this.at, this.contents.length());
        if at >= length {
            return Poll::Ready(None);
        }
        let chunk = match &this.contents {
            Contents::Held(data) => {
                let from = at as usize;
                data.slice(from..(from + CHUNK).min(data.len()))
            }
            Contents::OnDisk(file, _) => {
                if this.piece.is_empty() {
                    let reading = this.reading.get_or_insert_with(|| {
                        let file = file.clone();
                        let more = (length - at).min(PIECE as u64) as usize;
                        tokio::task::spawn_blocking(move || read_piece(&file, at, more))
                    });
                    let read = ready!(Pin::new(reading).poll(cx));
                    this.reading = None;
                    match read.map_err(io::Error::other).and_then(|read| read) {
                        Ok(piece) => this.piece = piece,
                        Err(error) => return Poll::Ready(Some(Err(error))),
                    }
                }
                let taken = this.piece.len().min(CHUNK);
                this.piece.split_to(taken)
            }
        };
        this.at += chunk.len() as u64;
        this.given.store(this.at, Relaxed);
        if let Some(progress) = &this.progress {
            progress.sent.fetch_add(chunk.len() as u64, Relaxed);
        }
        Poll::Ready(Some(Ok(Frame::data(chunk))))
    }

    fn is_end_stream(&self) -> bool {
        self.at >= self.contents.length()
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.contents.length() - self.at)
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
        let mut body = Counted::new(vec![0; 100_000].into(), Some(Arc::clone(&progress)));
        let waker = std::task::Waker::noop();
        let mut cx = Context::from_waker(waker);
        let first = http_body::Body::poll_frame(Pin::new(&mut body), &mut cx);
        assert!(matches!(first, Poll::Ready(Some(Ok(_)))));
        assert_eq!(progress.stage(), Stage::Uploading { percent: 32 });
        assert_eq!(body.given().load(Relaxed), CHUNK as u64);
    }

    /// A file an earlier try sent counts as gone from the start of the next.
    #[test]
    fn a_file_kept_from_an_earlier_try_counts_as_gone() {
        let progress = Progress::new(2);
        progress.prepared(300);
        progress.restart();
        progress.kept(300);
        assert_eq!(
            progress.stage(),
            Stage::Processing {
                prepared: 1,
                total: 2
            }
        );
        progress.prepared(100);
        assert_eq!(progress.stage(), Stage::Uploading { percent: 75 });
    }

    /// All that's left of `body`, and the most it held of its file.
    async fn taken(body: &mut Counted) -> io::Result<(Vec<u8>, usize)> {
        let (mut all, mut most) = (Vec::new(), 0);
        while let Some(frame) =
            std::future::poll_fn(|cx| http_body::Body::poll_frame(Pin::new(&mut *body), cx)).await
        {
            let chunk = frame?.into_data().expect("data");
            most = most.max(body.piece.len() + chunk.len());
            all.extend_from_slice(&chunk);
        }
        Ok((all, most))
    }

    #[tokio::test]
    async fn a_large_file_goes_from_the_disk_a_piece_at_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("clip.mp4");
        let length = HELD_WHOLE as usize + PIECE / 2 + 7;
        let whole: Vec<u8> = (0..length).map(|at| (at / 251 + at) as u8).collect();
        std::fs::write(&path, &whole).unwrap();
        let contents = Contents::open(&path).unwrap();
        assert!(matches!(&contents, Contents::OnDisk(_, size) if *size == length as u64));

        let progress = Arc::new(Progress::new(1));
        progress.prepared(contents.length());
        let mut body = Counted::new(contents.clone(), Some(Arc::clone(&progress)));
        let (sent, held) = taken(&mut body).await.unwrap();
        assert!(sent == whole, "the file as it is");
        assert!(held <= PIECE, "{held} bytes held at once");
        assert_eq!(progress.stage(), Stage::Uploading { percent: 100 });

        // Cut short meanwhile, it fails rather than send less than it said.
        File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_len(HELD_WHOLE))
            .unwrap();
        assert!(taken(&mut Counted::new(contents, None)).await.is_err());

        // A small one is read as it's opened.
        assert!(matches!(
            Contents::open(&path).unwrap(),
            Contents::Held(data) if data.len() as u64 == HELD_WHOLE
        ));
        assert!(Contents::open(&folder.path().join("gone")).is_err());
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
