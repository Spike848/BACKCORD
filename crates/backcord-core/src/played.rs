//! The files of the videos, voice messages and sound files played lately, on
//! disk, so playing one again, or on from where it was left, downloads only
//! what isn't there. They fill in as [`crate::playback`] downloads them, in any
//! order, and are readied with their first bytes while the pointer is on them.
//! They go with BACKCORD, or the account's connection, as it closes; until then the
//! least lately played go once they take more than [`MOST_BYTES`].

use std::{
    collections::VecDeque,
    fs::File,
    future::Future,
    io::{Read, Seek, SeekFrom, Write},
    ops::Deref,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, Result};
use backcord_discord::api::FilePart;
use futures_util::{Stream, StreamExt};

use crate::video_player::Ranges;

/// The most the files kept take on disk, and how many are kept.
const MOST_BYTES: u64 = 512 << 20;
const MOST_FILES: usize = 64;
/// How much of a file's start is readied while the pointer is on it: enough
/// to open it and show or hear its first moments.
const WARM: u64 = 256 << 10;
/// The largest index at a file's end readied with it.
const WARM_INDEX: u64 = 1 << 20;
/// How much of a file's start says where an MP4's index is.
pub(crate) const HEAD: usize = 4096;

/// How a file's download follows whoever reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reach {
    /// A byte waited for this far ahead of the part arriving comes with it,
    /// rather than from a part of its own.
    pub near: u64,
    /// A part asked for where the reader waited runs at least this far before
    /// another wait moves the download, so a file whose sound lies far from
    /// its pictures still downloads.
    pub least_run: u64,
    /// How much of the file's end opening it reads, besides an MP4's index.
    pub tail: u64,
}

pub(crate) const VIDEO: Reach = Reach {
    near: 1 << 20,
    least_run: 1 << 20,
    tail: 0,
};
/// A sound file: FFmpeg reads an Ogg file's last page (64 KB at most) for its
/// length, and an MP3's last bytes for its tag.
pub(crate) const SOUND: Reach = Reach {
    near: 192 << 10,
    least_run: 64 << 10,
    tail: 66 << 10,
};
/// A voice message, whose length its message tells.
pub(crate) const VOICE: Reach = Reach { tail: 0, ..SOUND };

/// A file being played, or played lately. It's deleted once nothing holds it.
pub struct Played {
    path: tempfile::TempPath,
    have: Mutex<Have>,
}

/// What of a file is on disk, and its whole size, once known.
#[derive(Default)]
struct Have {
    ranges: Ranges,
    size: Option<u64>,
}

impl Played {
    /// An empty file in `directory`.
    pub(crate) fn create(directory: &Path) -> Result<Self> {
        std::fs::create_dir_all(directory).context("could not keep the file")?;
        let file = tempfile::Builder::new()
            .prefix("played-")
            .tempfile_in(directory)
            .context("could not keep the file")?;
        let (handle, path) = file.into_parts();
        sparse(&handle);
        Ok(Self {
            path,
            have: Mutex::default(),
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The file, to write what arrives into.
    pub(crate) fn writer(&self) -> Result<File> {
        File::options()
            .write(true)
            .open(&self.path)
            .context("could not keep the file")
    }

    fn lock(&self) -> MutexGuard<'_, Have> {
        self.have
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Bytes from `from` up to `to` were written.
    pub(crate) fn arrived(&self, from: u64, to: u64, size: Option<u64>) {
        let mut have = self.lock();
        have.ranges.add(from, to);
        have.size = have.size.or(size);
    }

    pub(crate) fn ranges(&self) -> Ranges {
        self.lock().ranges.clone()
    }

    pub(crate) fn size(&self) -> Option<u64> {
        self.lock().size
    }

    /// How much of it is on disk.
    fn bytes(&self) -> u64 {
        self.lock().ranges.bytes()
    }

    /// Whether what [`warm`] fetches first is there.
    pub(crate) fn warmed(&self) -> bool {
        let have = self.lock();
        let run = have.ranges.run(0);
        run >= WARM || have.size.is_some_and(|size| run >= size)
    }

    /// Its first bytes, up to [`HEAD`], as far as they're there.
    pub(crate) fn head(&self) -> Result<Vec<u8>> {
        let mut head = Vec::with_capacity(HEAD);
        File::open(&self.path)?
            .take((HEAD as u64).min(self.lock().ranges.run(0)))
            .read_to_end(&mut head)?;
        Ok(head)
    }

    /// Writes a part asked for from `from` as it arrives, up to `most`
    /// bytes of it. A server that sent the file from elsewhere is left for
    /// playing it.
    async fn keep<S, B>(&self, mut part: FilePart<S>, from: u64, most: u64) -> Result<()>
    where
        S: Stream<Item = Result<B>> + Unpin,
        B: Deref<Target = [u8]>,
    {
        if part.start != from {
            return Ok(());
        }
        let mut file = self.writer()?;
        file.seek(SeekFrom::Start(from))?;
        let mut at = from;
        while at < from + most
            && let Some(chunk) = part.chunks.next().await
        {
            let chunk = chunk?;
            file.write_all(&chunk)?;
            let to = at + chunk.len() as u64;
            self.arrived(at, to, part.size);
            at = to;
        }
        Ok(())
    }
}

/// Readies `played`, which someone may play: its first bytes, then what opening
/// it reads at its end. `fetch(from, to)` asks for its bytes, as
/// [`crate::playback::download`]'s does.
pub(crate) async fn warm<F, P, S, B>(played: &Played, reach: Reach, mut fetch: F) -> Result<()>
where
    F: FnMut(u64, Option<u64>) -> P,
    P: Future<Output = Result<FilePart<S>>>,
    S: Stream<Item = Result<B>> + Unpin,
    B: Deref<Target = [u8]>,
{
    if !played.warmed() {
        let from = played.ranges().run(0);
        let part = fetch(from, Some(WARM)).await?;
        played.keep(part, from, WARM - from).await?;
    }
    let Some(size) = played.size() else {
        return Ok(());
    };
    let end = index_at(&played.head()?, size)
        .or_else(|| (reach.tail > 0).then(|| size.saturating_sub(reach.tail)));
    if let Some(end) = end
        && size - end <= WARM_INDEX
        && played.ranges().run(end) == 0
    {
        let part = fetch(end, None).await?;
        played.keep(part, end, WARM_INDEX).await?;
    }
    Ok(())
}

/// Where an MP4's index starts when it comes after its pictures, as OBS and
/// many recorders write them, from the boxes at the file's start; none when
/// it comes first, or `head` doesn't tell.
pub(crate) fn index_at(head: &[u8], size: u64) -> Option<u64> {
    if !head.get(4..)?.starts_with(b"ftyp") {
        return None;
    }
    let mut at = 0u64;
    loop {
        let rest = head.get(usize::try_from(at).ok()?..)?;
        let (length, rest) = rest.split_first_chunk::<4>()?;
        let (kind, rest) = rest.split_first_chunk::<4>()?;
        let length = match u32::from_be_bytes(*length) {
            // To the file's end.
            0 => return None,
            1 => u64::from_be_bytes(*rest.first_chunk::<8>()?),
            length => u64::from(length),
        };
        if length < 8 {
            return None;
        }
        let end = at.checked_add(length)?;
        match kind {
            b"moov" => return None,
            b"mdat" => return (end < size).then_some(end),
            _ => at = end,
        }
    }
}

/// The files kept, the latest played last, by their links.
#[derive(Default)]
pub(crate) struct Shelf(VecDeque<(String, Arc<Played>)>);

impl Shelf {
    /// The file at `url` as far as it's kept, or an empty one in
    /// `directory`.
    pub(crate) fn take(&mut self, url: &str, directory: &Path) -> Result<Arc<Played>> {
        let name = name(url);
        let kept = self
            .0
            .iter()
            .position(|(known, _)| *known == name)
            .and_then(|at| self.0.remove(at));
        let played = match kept {
            Some((_, played)) => played,
            None => Arc::new(Played::create(directory)?),
        };
        self.0.push_back((name, played.clone()));
        self.trim(1);
        Ok(played)
    }

    /// Lets go of what's over the bounds, once nothing plays.
    pub(crate) fn settle(&mut self) {
        self.trim(0);
    }

    fn trim(&mut self, least: usize) {
        let bytes = |shelf: &Self| {
            shelf
                .0
                .iter()
                .map(|(_, played)| played.bytes())
                .sum::<u64>()
        };
        while self.0.len() > least && (self.0.len() > MOST_FILES || bytes(self) > MOST_BYTES) {
            self.0.pop_front();
        }
    }
}

/// What a file is known by: its link without the signature that changes each
/// time Discord gives it.
fn name(url: &str) -> String {
    let Some((path, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or_default();
            !matches!(key, "" | "ex" | "is" | "hm")
        })
        .collect();
    if kept.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

/// Lets `file` have holes. Without it Windows writes zeros over everything
/// before a byte written far into it, as a video's index at its end is, while
/// the video waits; other systems' files have holes as they are.
#[cfg(windows)]
fn sparse(file: &File) {
    use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr};

    const FSCTL_SET_SPARSE: u32 = 0x0009_00c4;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            device: *mut c_void,
            code: u32,
            input: *const c_void,
            input_size: u32,
            output: *mut c_void,
            output_size: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }

    let mut returned = 0;
    // SAFETY: the handle is the open file's; this control takes no input and
    // gives no output, and `returned` outlives the call.
    let done = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut returned,
            ptr::null_mut(),
        )
    };
    if done == 0 {
        // As on a FAT disk: it still plays, only later.
        tracing::debug!("a played file can't have holes here");
    }
}

#[cfg(not(windows))]
fn sparse(_file: &File) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box of an MP4: its length, its kind, and nothing in it.
    fn boxed(kind: &[u8; 4], length: u32) -> Vec<u8> {
        let mut made = length.to_be_bytes().to_vec();
        made.extend_from_slice(kind);
        made
    }

    #[test]
    fn finds_an_index_after_the_pictures() {
        let mut head = boxed(b"ftyp", 16);
        head.resize(16, 0);
        let start = head.clone();
        head.extend(boxed(b"free", 8));
        head.extend(boxed(b"mdat", 5_000_000));
        assert_eq!(index_at(&head, 6_000_000), Some(5_000_024));
        assert_eq!(index_at(&head, 5_000_024), None, "nothing after them");

        // Past 4 GB, the length comes after the kind.
        let mut long = start.clone();
        long.extend(boxed(b"mdat", 1));
        long.extend_from_slice(&5_000_000_000u64.to_be_bytes());
        assert_eq!(index_at(&long, 6_000_000_000), Some(5_000_000_016));

        let mut first = start.clone();
        first.extend(boxed(b"moov", 900));
        assert_eq!(index_at(&first, 6_000_000), None, "the index comes first");
        let mut open = start;
        open.extend(boxed(b"mdat", 0));
        assert_eq!(index_at(&open, 6_000_000), None);
        assert_eq!(index_at(b"OggS and more of it", 6_000_000), None);
        assert_eq!(index_at(&[], 0), None);
    }

    #[test]
    fn a_file_is_known_by_its_link_whatever_its_signature() {
        let link = "https://cdn.discordapp.com/attachments/1/2/a.mp4";
        assert_eq!(name(link), link);
        assert_eq!(name(&format!("{link}?ex=66&is=65&hm=ab&")), link);
        assert_eq!(name("https://x/v?id=7&ex=1"), "https://x/v?id=7");
    }

    #[test]
    fn the_files_played_lately_are_kept_up_to_a_bound() {
        let directory = tempfile::tempdir().unwrap();
        let mut shelf = Shelf::default();
        let first = shelf.take("https://x/1?ex=1", directory.path()).unwrap();
        first.arrived(0, MOST_BYTES / 2, Some(MOST_BYTES));
        let path = first.path().to_path_buf();
        drop(first);
        let again = shelf.take("https://x/1?ex=2", directory.path()).unwrap();
        assert_eq!(again.ranges().run(0), MOST_BYTES / 2, "as it was left");
        drop(again);
        let second = shelf.take("https://x/2", directory.path()).unwrap();
        second.arrived(0, MOST_BYTES, None);
        assert!(path.exists());
        shelf.settle();
        assert!(!path.exists(), "the least lately played goes");
        assert_eq!(shelf.0.len(), 1);
        // One larger than all that's kept goes once it stops.
        second.arrived(MOST_BYTES, MOST_BYTES + 1, None);
        shelf.settle();
        assert!(shelf.0.is_empty());
        assert!(second.path().exists(), "while it's held, it stays");
    }

    #[tokio::test]
    async fn readying_a_file_takes_its_start_and_its_index() {
        let mut file = boxed(b"ftyp", 16);
        file.resize(16, 0);
        file.extend(boxed(b"mdat", 3 << 20));
        file.resize(16 + (3 << 20), 1);
        let index = file.len() as u64;
        file.extend(boxed(b"moov", 5000));
        file.resize(file.len() + 4992, 2);
        let directory = tempfile::tempdir().unwrap();
        let played = Played::create(directory.path()).unwrap();
        let mut asked = Vec::new();
        for _ in 0..2 {
            warm(&played, VIDEO, |from, to| {
                asked.push((from, to));
                let end = to.unwrap_or(file.len() as u64) as usize;
                std::future::ready(Ok(FilePart {
                    start: from,
                    size: Some(file.len() as u64),
                    chunks: futures_util::stream::iter([Ok(file[from as usize..end].to_vec())]),
                }))
            })
            .await
            .unwrap();
        }
        assert_eq!(asked, [(0, Some(WARM)), (index, None)], "once");
        let kept = std::fs::read(played.path()).unwrap();
        assert_eq!(kept.len(), file.len());
        assert_eq!(kept[..WARM as usize], file[..WARM as usize]);
        assert_eq!(kept[index as usize..], file[index as usize..]);
        assert_eq!(played.ranges().run(WARM), 0, "the rest waits");
    }
}
