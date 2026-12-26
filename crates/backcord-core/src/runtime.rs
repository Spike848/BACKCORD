use std::{
    future::Future,
    pin::Pin,
    sync::{Condvar, Mutex, PoisonError},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    runtime::{Builder, Runtime},
    task::{JoinError, JoinHandle},
};

/// Shared network workers, separate from the client's UI executor.
pub struct BackgroundRuntime {
    runtime: Runtime,
}

impl BackgroundRuntime {
    pub fn new() -> std::io::Result<Self> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("backcord-network")
            .enable_all()
            .build()?;
        Ok(Self { runtime })
    }

    pub fn spawn<F>(&self, future: F) -> BackgroundTask<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        BackgroundTask {
            handle: self.runtime.spawn(future),
        }
    }

    /// Runs blocking work, such as a platform call, on Tokio's blocking pool.
    pub fn spawn_blocking<F, T>(&self, work: F) -> BackgroundTask<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        BackgroundTask {
            handle: self.runtime.spawn_blocking(work),
        }
    }

    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }
}

/// Dropping a task handle cancels its Tokio work.
pub struct BackgroundTask<T> {
    handle: JoinHandle<T>,
}

impl<T> Future for BackgroundTask<T> {
    type Output = Result<T, JoinError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.handle).poll(cx)
    }
}

impl<T> Drop for BackgroundTask<T> {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

/// Work off the window's thread that BACKCORD's end waits for, a moment at
/// most: how much of it goes on. The process ends with its main thread,
/// whatever the others are at.
pub(crate) struct Busy {
    going: Mutex<usize>,
    ended: Condvar,
}

impl Busy {
    pub(crate) const fn new() -> Self {
        Self {
            going: Mutex::new(0),
            ended: Condvar::new(),
        }
    }

    /// Counts a piece of work until what this gives is dropped.
    pub(crate) fn begin(&'static self) -> Working {
        *self.going.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Working(self)
    }

    /// Waits for all of it to end, `within` at most; whether it did.
    pub(crate) fn wait(&self, within: Duration) -> bool {
        let going = self.going.lock().unwrap_or_else(PoisonError::into_inner);
        let (going, _) = self
            .ended
            .wait_timeout_while(going, within, |going| *going > 0)
            .unwrap_or_else(PoisonError::into_inner);
        *going == 0
    }
}

/// A piece of work [`Busy`] counts.
pub(crate) struct Working(&'static Busy);

impl Drop for Working {
    fn drop(&mut self) {
        *self.0.going.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        self.0.ended.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::oneshot;

    #[test]
    fn the_end_waits_for_the_work_going_on_but_not_for_ever() {
        static BUSY: Busy = Busy::new();
        assert!(BUSY.wait(Duration::ZERO), "nothing goes on");
        let (one, other) = (BUSY.begin(), BUSY.begin());
        drop(one);
        assert!(!BUSY.wait(Duration::from_millis(10)), "one still does");
        let ends = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(other);
        });
        assert!(BUSY.wait(Duration::from_secs(20)));
        ends.join().unwrap();
    }

    #[test]
    fn background_work_can_use_tokio_and_return_a_value() {
        let runtime = BackgroundRuntime::new().unwrap();
        let task = runtime.spawn(async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            42
        });
        assert_eq!(runtime.block_on(task).unwrap(), 42);
    }

    #[test]
    fn dropping_a_task_releases_its_background_resources() {
        struct NotifyOnDrop(Option<oneshot::Sender<()>>);
        impl Drop for NotifyOnDrop {
            fn drop(&mut self) {
                let _ = self.0.take().unwrap().send(());
            }
        }

        let runtime = BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let (started_tx, started_rx) = oneshot::channel();
            let (stopped_tx, stopped_rx) = oneshot::channel();
            let task = runtime.spawn(async move {
                let _guard = NotifyOnDrop(Some(stopped_tx));
                started_tx.send(()).unwrap();
                std::future::pending::<()>().await;
            });
            tokio::time::timeout(Duration::from_secs(2), started_rx)
                .await
                .unwrap()
                .unwrap();
            drop(task);
            tokio::time::timeout(Duration::from_secs(2), stopped_rx)
                .await
                .unwrap()
                .unwrap();
        });
    }
}
