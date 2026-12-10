//! A switch a reading thread waits on: while it's off the thread sleeps
//! with no wakeups at all, rather than looking again every second.

use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use std::thread::Thread;

/// Whether a reader is wanted, and the thread that reads.
pub(crate) struct Wanted {
    on: AtomicBool,
    reader: Mutex<Option<Thread>>,
}

impl Wanted {
    pub(crate) const fn new() -> Self {
        Self {
            on: AtomicBool::new(false),
            reader: Mutex::new(None),
        }
    }

    /// Turns it on or off; on, the reader waiting goes on at once.
    pub(crate) fn set(&self, on: bool) {
        self.on.store(on, Ordering::Release);
        if on
            && let Some(reader) = self
                .reader
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
        {
            reader.unpark();
        }
    }

    pub(crate) fn get(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    /// On the reading thread: returns once it's wanted, parked until then.
    pub(crate) fn wait(&self) {
        if self.get() {
            return;
        }
        *self.reader.lock().unwrap_or_else(PoisonError::into_inner) = Some(std::thread::current());
        // An unpark between the look and the park isn't lost: the park
        // returns at once.
        while !self.get() {
            std::thread::park();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::Duration;

    use super::Wanted;

    #[test]
    fn a_reader_waits_without_waking_while_off_and_goes_on_when_on() {
        static WANTED: Wanted = Wanted::new();
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&reads);
        std::thread::spawn(move || {
            loop {
                WANTED.wait();
                counted.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(reads.load(Ordering::SeqCst), 0, "off: no read");
        WANTED.set(true);
        std::thread::sleep(Duration::from_millis(100));
        assert!(reads.load(Ordering::SeqCst) > 0, "on: it reads");
        WANTED.set(false);
        std::thread::sleep(Duration::from_millis(50));
        let stopped = reads.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(reads.load(Ordering::SeqCst), stopped, "off again: still");
        WANTED.set(true);
        std::thread::sleep(Duration::from_millis(100));
        assert!(reads.load(Ordering::SeqCst) > stopped, "and on again");
    }
}
