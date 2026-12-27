//! Work given up before anything of it is sent: a request waiting for
//! Discord's limits, or for the person to confirm it, ends as soon as it's
//! no longer wanted, and one on its way or taken already goes on to its
//! outcome, which is never lost.

use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

/// Nothing sent yet, or all that was sent was refused.
const WAITING: u8 = 0;
/// A request is on its way, or its answer never came.
const GOING: u8 = 1;
/// A request was answered: what's left of the work goes on.
const ANSWERED: u8 = 2;

/// How often the work's owner is asked whether it's still wanted.
const EVERY: Duration = Duration::from_millis(250);

tokio::task_local! {
    static SENT: Arc<AtomicU8>;
}

fn turn(from: u8, to: u8) {
    let _ = SENT.try_with(|sent| {
        let _ = sent.compare_exchange(from, to, Ordering::SeqCst, Ordering::SeqCst);
    });
}

/// A request of the running work goes out.
pub fn going() {
    turn(WAITING, GOING);
}

/// Discord answered the one that went out.
pub fn answered() {
    turn(GOING, ANSWERED);
}

/// Discord didn't take the one that went out, by a 429: it waits to go again.
pub fn refused() {
    turn(GOING, WAITING);
}

/// The work waits for the person, however far it came.
pub(crate) fn asking() {
    let _ = SENT.try_with(|sent| sent.store(WAITING, Ordering::SeqCst));
}

/// Does `work`, or gives it up, with none, once `stopped` and nothing it
/// sent may have been taken.
pub async fn unless_stopped<F: Future>(
    work: F,
    stopped: &(dyn Fn() -> bool + Sync),
) -> Option<F::Output> {
    let sent = Arc::new(AtomicU8::new(WAITING));
    let work = SENT.scope(sent.clone(), work);
    tokio::pin!(work);
    loop {
        tokio::select! {
            biased;
            done = &mut work => return Some(done),
            () = tokio::time::sleep(EVERY) => {}
        }
        if sent.load(Ordering::SeqCst) == WAITING && stopped() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn work_ends_before_it_sends_and_goes_on_after() {
        let forever = std::future::pending::<()>();
        assert_eq!(unless_stopped(forever, &|| true).await, None);
        let sent = async {
            going();
            tokio::time::sleep(EVERY * 2).await;
            answered();
            // Another request of the same work, refused: it still goes on.
            going();
            refused();
            tokio::time::sleep(EVERY * 2).await;
            7
        };
        assert_eq!(unless_stopped(sent, &|| true).await, Some(7));
        let refused_first = async {
            going();
            refused();
            std::future::pending::<()>().await;
        };
        assert_eq!(unless_stopped(refused_first, &|| true).await, None);
        let confirming = async {
            going();
            answered();
            asking();
            std::future::pending::<()>().await;
        };
        assert_eq!(unless_stopped(confirming, &|| true).await, None);
    }
}
