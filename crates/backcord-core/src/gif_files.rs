//! The files of the GIF picker's tiles that nothing keeps on the disk: those
//! of a search and of the trending GIFs, which come straight from Klipy, Tenor
//! or Giphy. The picker lets go of a tile's picture as it scrolls away or
//! closes, and scrolling back, searching again or opening it again downloaded
//! the same file again. They stay in memory alone, so no search leaves a
//! trace, up to [`ROOM`], the one used longest ago out first; all go as the
//! account is left, as App Lock shuts, and once unused for an hour. A tile
//! that shows plays from the file here rather than from a copy.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// The most bytes of files kept.
const ROOM: usize = 16 * 1024 * 1024;

static FILES: Mutex<Files> = Mutex::new(Files::new());

fn files() -> MutexGuard<'static, Files> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

struct File {
    url: String,
    data: Arc<[u8]>,
    used: Instant,
}

struct Files {
    /// The one used longest ago first.
    kept: VecDeque<File>,
    bytes: usize,
    /// How many times all were let go of.
    forgotten: u64,
}

impl Files {
    const fn new() -> Self {
        Self {
            kept: VecDeque::new(),
            bytes: 0,
            forgotten: 0,
        }
    }

    fn take(&mut self, url: &str) -> Option<File> {
        let at = self.kept.iter().position(|file| file.url == url)?;
        let file = self.kept.remove(at)?;
        self.bytes -= file.data.len();
        Some(file)
    }

    fn put(&mut self, file: File) {
        self.bytes += file.data.len();
        self.kept.push_back(file);
    }

    fn find(&mut self, url: &str, now: Instant) -> Option<Arc<[u8]>> {
        let file = self.take(url)?;
        let data = file.data.clone();
        self.put(File { used: now, ..file });
        Some(data)
    }

    fn keep(&mut self, url: &str, data: Arc<[u8]>, asked: u64, now: Instant) {
        if asked != self.forgotten || data.len() > ROOM {
            return;
        }
        let _ = self.take(url);
        self.put(File {
            url: url.to_owned(),
            data,
            used: now,
        });
        while self.bytes > ROOM {
            let Some(oldest) = self.kept.pop_front() else {
                break;
            };
            self.bytes -= oldest.data.len();
        }
    }

    fn rest(&mut self, unused: Duration, now: Instant) {
        self.kept
            .retain(|file| now.saturating_duration_since(file.used) < unused);
        self.bytes = self.kept.iter().map(|file| file.data.len()).sum();
    }

    fn forget(&mut self) {
        *self = Self {
            forgotten: self.forgotten + 1,
            ..Self::new()
        };
    }
}

/// The file kept of the GIF at `url`.
pub fn find(url: &str) -> Option<Arc<[u8]>> {
    files().find(url, Instant::now())
}

/// How many times the files were let go of ([`forget`]): one asked for
/// before the last isn't kept when it comes.
pub fn forgotten() -> u64 {
    files().forgotten
}

/// Keeps the file of the GIF at `url`, asked for when [`forgotten`] was
/// `asked`.
pub fn keep(url: &str, data: Arc<[u8]>, asked: u64) {
    files().keep(url, data, asked, Instant::now());
}

/// Lets go of all of them, and of those still on their way as they come.
pub fn forget() {
    files().forget();
}

/// Lets go of those not used for `unused`.
pub fn rest(unused: Duration) {
    files().rest(unused, Instant::now());
}

/// What they take, and how many there are.
pub fn held() -> (u64, usize) {
    let files = files();
    (files.bytes as u64, files.kept.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: usize = 1024 * 1024;

    fn file(size: usize) -> Arc<[u8]> {
        vec![7; size].into()
    }

    #[test]
    fn the_one_used_longest_ago_goes_first_and_never_past_the_room() {
        let now = Instant::now();
        let mut files = Files::new();
        for name in ["a", "b", "c", "d"] {
            files.keep(name, file(4 * MIB), 0, now);
        }
        assert_eq!((files.bytes, files.kept.len()), (ROOM, 4), "all fit");
        assert!(files.find("a", now).is_some(), "scrolled back to");
        files.keep("e", file(MIB), 0, now);
        assert!(files.find("b", now).is_none(), "the oldest");
        assert_eq!((files.bytes, files.kept.len()), (13 * MIB, 4));
        for name in ["a", "c", "d", "e"] {
            assert!(files.find(name, now).is_some(), "{name}");
        }
        // The same one again takes its own place.
        files.keep("e", file(2 * MIB), 0, now);
        assert_eq!((files.bytes, files.kept.len()), (14 * MIB, 4));
        // One that would never fit pushes nothing out.
        files.keep("huge", file(ROOM + 1), 0, now);
        assert!(files.find("huge", now).is_none());
        assert_eq!(files.kept.len(), 4);
    }

    #[test]
    fn one_asked_for_before_they_went_isnt_kept_after() {
        let now = Instant::now();
        let mut files = Files::new();
        let asked = files.forgotten;
        files.keep("a", file(10), asked, now);
        files.forget();
        assert_eq!((files.bytes, files.kept.len()), (0, 0));
        files.keep("late", file(10), asked, now);
        assert!(files.find("late", now).is_none(), "the last account's");
        files.keep("new", file(10), files.forgotten, now);
        assert!(files.find("new", now).is_some());
    }

    #[test]
    fn those_unused_for_an_hour_go() {
        let hour = Duration::from_secs(60 * 60);
        let start = Instant::now();
        let mut files = Files::new();
        files.keep("left", file(10), 0, start);
        files.keep("used", file(20), 0, start);
        assert!(files.find("used", start + hour / 2).is_some());
        files.rest(hour, start + hour);
        assert!(files.find("left", start + hour).is_none());
        assert_eq!((files.bytes, files.kept.len()), (20, 1));
    }
}
