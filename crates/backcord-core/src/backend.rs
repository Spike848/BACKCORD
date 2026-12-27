//! Matrix and voice task ownership shared by native UI adapters.

use std::{future::Future, path::PathBuf, sync::Arc, time::Duration};

use tokio::sync::{
    Mutex,
    mpsc::{self, UnboundedReceiver, UnboundedSender},
};

use crate::{
    chat::{self, Command, Ended, Event, Start},
    runtime::{BackgroundRuntime, BackgroundTask},
};

/// Said when an actor started again found no login any more: the sign-in
/// shows, saying so.
pub const LOGIN_GONE: &str =
    "BACKCORD couldn't find this device's Discord login any more. Sign in again.";

/// Keep this handle for the signed-in client's lifetime, independently of the
/// selected conversation. Drop it on the client thread to cancel network work.
/// Explicit logout is a command, so the session is revoked only after voice and
/// sync have stopped successfully.
///
/// The chat actor behind it is started again when it stops on its own (a
/// panic, or Discord couldn't start while a login is kept), a little later
/// each time (`Retry`): only signing out, switching accounts, or a login
/// that isn't there or was refused ends it, so nobody is left on the
/// sign-in with a login that works.
pub struct Backend {
    commands: UnboundedSender<Command>,
    _actor: BackgroundTask<()>,
    // The actor must be cancelled before its runtime is released.
    _runtime: Arc<BackgroundRuntime>,
}

impl Backend {
    pub fn start(
        runtime: Arc<BackgroundRuntime>,
        root: PathBuf,
        start: Start,
    ) -> (Self, UnboundedReceiver<Event>) {
        let (commands, receiver) = mpsc::unbounded_channel();
        let (sender, events) = mpsc::unbounded_channel();
        let receiver = Arc::new(Mutex::new(receiver));
        let told = sender.clone();
        let actor = runtime.spawn(keep_running(
            start,
            move |start| chat::run_once(root.clone(), start, receiver.clone(), told.clone()),
            sender,
            Retry::default(),
        ));
        (
            Self {
                commands,
                _actor: actor,
                _runtime: runtime,
            },
            events,
        )
    }
    /// What sends it commands from another thread, such as one that waits
    /// for a disk first. One sent after the backend ended goes nowhere.
    pub fn sender(&self) -> UnboundedSender<Command> {
        self.commands.clone()
    }
    /// Return the command on failure so the application can clear pending
    /// state; boxed, as failing is rare and a command large.
    pub fn send(&self, command: Command) -> Result<(), Box<Command>> {
        self.commands
            .send(command)
            .map_err(|error| Box::new(error.0))
    }
}

/// How long the backend waits before starting its actor again: `first`
/// after one failure, doubled after each failure in a row, `most` at most.
/// A run that lasted `ran_well` worked, and the count starts over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Retry {
    pub first: Duration,
    pub most: Duration,
    pub ran_well: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(2),
            most: Duration::from_secs(60),
            ran_well: Duration::from_secs(120),
        }
    }
}

impl Retry {
    /// The wait after `failures` failures in a row, the first being 1.
    pub(crate) fn wait(&self, failures: u32) -> Duration {
        let times = 1u32
            .checked_shl(failures.saturating_sub(1))
            .unwrap_or(u32::MAX);
        self.first.saturating_mul(times).min(self.most)
    }
}

/// Stops a run of the actor when the backend lets go of it: dropping a
/// Tokio task's handle alone leaves it running.
struct Abort<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for Abort<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs the actor, each run on a task of its own, and starts it again,
/// with `Start::Restore`, when a run panics or fails ([`Ended::Failed`]),
/// waiting as `retry` says and telling the window why
/// ([`Event::Restarting`]). A run that ended as meant ends it; so does one
/// that found no login, which, after a restart, signs the window out.
pub(crate) async fn keep_running<F, R>(
    mut start: Start,
    mut attempt: F,
    events: UnboundedSender<Event>,
    retry: Retry,
) where
    F: FnMut(Start) -> R,
    R: Future<Output = Ended> + Send + 'static,
{
    let mut failures = 0u32;
    let mut restarted = false;
    loop {
        let began = tokio::time::Instant::now();
        let mut run = Abort(tokio::spawn(attempt(start)));
        let why = match (&mut run.0).await {
            Ok(Ended::Done) => return,
            Ok(Ended::SignedOut) => {
                // The window was signed in before the restart: it goes to
                // the sign-in, rather than staying with nothing behind it.
                if restarted {
                    tracing::warn!("BACKCORD's chat started again without a login; signing out");
                    let _ = events.send(Event::LoggedOut);
                    let _ = events.send(Event::Error(LOGIN_GONE.into()));
                }
                return;
            }
            Ok(Ended::Failed(why)) => {
                tracing::warn!(why = %why, "BACKCORD's chat stopped; starting it again");
                why
            }
            Err(error) if error.is_panic() => {
                let message = panic_message(error.into_panic());
                tracing::error!(
                    message = %message,
                    "BACKCORD's chat stopped on a panic; starting it again"
                );
                "BACKCORD's connection stopped on an internal error.".to_owned()
            }
            // Cancelled: the runtime is closing.
            Err(_) => return,
        };
        // Nobody reads what it would say any more.
        if events.is_closed() {
            return;
        }
        if began.elapsed() >= retry.ran_well {
            failures = 0;
        }
        failures = failures.saturating_add(1);
        let wait = retry.wait(failures);
        tracing::info!(
            failures,
            wait_s = wait.as_secs_f32(),
            "BACKCORD's chat starts again after a wait"
        );
        let _ = events.send(Event::Restarting(format!(
            "{}. BACKCORD tries again in {} s.",
            why.trim_end().trim_end_matches('.'),
            wait.as_secs().max(1)
        )));
        tokio::time::sleep(wait).await;
        start = Start::Restore;
        restarted = true;
    }
}

/// What a panic said, as `panic!` gives it: a message, or a formatted
/// one; kept short for the log.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "(no message)".to_owned());
    message.chars().take(500).collect()
}

// Without Matrix, restoring depends on this machine's saved Discord login.
#[cfg(all(test, feature = "matrix"))]
mod tests {
    use super::*;

    #[test]
    fn failed_restore_closes_the_event_stream_and_rejects_commands() {
        let runtime = Arc::new(BackgroundRuntime::new().unwrap());
        let directory = tempfile::tempdir().unwrap();
        let (backend, mut events) =
            Backend::start(runtime.clone(), directory.path().into(), Start::Restore);
        runtime.block_on(async {
            let event = tokio::time::timeout(std::time::Duration::from_secs(2), events.recv())
                .await
                .unwrap();
            assert!(matches!(event, Some(Event::Error(_))));
            assert!(events.recv().await.is_none());
        });
        assert!(
            backend
                .send(Command::Logout)
                .is_err_and(|command| matches!(*command, Command::Logout))
        );
    }
}

#[cfg(test)]
mod restart_tests {
    use super::*;
    use std::sync::{
        Mutex as Shared,
        atomic::{AtomicUsize, Ordering},
    };

    /// Waits as short as a test can bear.
    const QUICK: Retry = Retry {
        first: Duration::from_millis(5),
        most: Duration::from_millis(20),
        ran_well: Duration::from_secs(60),
    };

    /// Runs `keep_running` on runs that end as `ends` says, one after the
    /// other (a `None` panics), and gives what the window heard, how many
    /// runs there were and whether each after the first restored.
    fn supervise(ends: Vec<Option<Ended>>) -> (Vec<Event>, usize, Vec<bool>) {
        let runtime = BackgroundRuntime::new().unwrap();
        let (sender, mut events) = mpsc::unbounded_channel();
        let runs = Arc::new(AtomicUsize::new(0));
        let restored = Arc::new(Shared::new(Vec::new()));
        let ends = Arc::new(ends);
        let attempt = {
            let (runs, restored) = (runs.clone(), restored.clone());
            move |start: Start| {
                let run = runs.fetch_add(1, Ordering::SeqCst);
                restored
                    .lock()
                    .unwrap()
                    .push(matches!(start, Start::Restore));
                let end = ends.get(run).cloned().flatten();
                async move {
                    match end {
                        Some(end) => end,
                        None => panic!("the actor broke"),
                    }
                }
            }
        };
        let start = Start::Login {
            homeserver: "h".into(),
            username: "u".into(),
            password: "p".into(),
        };
        runtime.block_on(keep_running(start, attempt, sender, QUICK));
        let mut heard = Vec::new();
        while let Ok(event) = events.try_recv() {
            heard.push(event);
        }
        let restored = restored.lock().unwrap().clone();
        (heard, runs.load(Ordering::SeqCst), restored)
    }

    #[test]
    fn a_run_that_ended_as_meant_is_not_started_again() {
        let (heard, runs, _) = supervise(vec![Some(Ended::Done)]);
        assert_eq!(runs, 1);
        assert!(heard.is_empty());
    }

    #[test]
    fn an_actor_that_panics_is_started_again_with_the_saved_login_and_says_so() {
        let (heard, runs, restored) = supervise(vec![None, Some(Ended::Done)]);
        assert_eq!(runs, 2);
        assert_eq!(restored, [false, true], "the restart restores");
        assert!(matches!(
            heard.as_slice(),
            [Event::Restarting(why)] if why.contains("internal error") && why.contains("tries again")
        ));
    }

    #[test]
    fn discord_that_couldnt_start_with_a_kept_login_is_tried_again_rather_than_signing_out() {
        let failed = || {
            Some(Ended::Failed(
                "Discord couldn't start: the credential store is busy".into(),
            ))
        };
        let (heard, runs, _) = supervise(vec![failed(), failed(), Some(Ended::Done)]);
        assert_eq!(runs, 3);
        assert!(heard.iter().all(|event| matches!(
            event,
            Event::Restarting(why) if why.starts_with("Discord couldn't start: the credential store is busy. BACKCORD tries again in")
        )));
        assert_eq!(heard.len(), 2);
        assert!(!heard.iter().any(|event| matches!(event, Event::LoggedOut)));
    }

    #[test]
    fn a_restart_that_finds_no_login_signs_the_window_out_saying_why() {
        let (heard, runs, _) = supervise(vec![
            Some(Ended::Failed("Discord couldn't start: offline".into())),
            Some(Ended::SignedOut),
        ]);
        assert_eq!(runs, 2);
        assert!(matches!(
            heard.as_slice(),
            [Event::Restarting(_), Event::LoggedOut, Event::Error(why)] if why == LOGIN_GONE
        ));
    }

    #[test]
    fn no_login_at_the_first_start_leaves_the_sign_in_as_it_is() {
        let (heard, runs, _) = supervise(vec![Some(Ended::SignedOut)]);
        assert_eq!(runs, 1);
        assert!(heard.is_empty(), "the run itself said why");
    }

    #[test]
    fn each_failure_in_a_row_waits_twice_as_long_up_to_a_minute() {
        let retry = Retry::default();
        let waits: Vec<u64> = (1..=8)
            .map(|failures| retry.wait(failures).as_secs())
            .collect();
        assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60, 60]);
        assert_eq!(retry.wait(u32::MAX).as_secs(), 60);
    }

    #[test]
    fn dropping_the_backend_stops_the_run_it_started() {
        let runtime = Arc::new(BackgroundRuntime::new().unwrap());
        let (stopped_tx, stopped_rx) = std::sync::mpsc::channel::<()>();
        struct Told(std::sync::mpsc::Sender<()>);
        impl Drop for Told {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let (sender, _events) = mpsc::unbounded_channel();
        let task = runtime.spawn(keep_running(
            Start::Restore,
            move |_| {
                let told = Told(stopped_tx.clone());
                async move {
                    let _told = told;
                    std::future::pending::<Ended>().await
                }
            },
            sender,
            QUICK,
        ));
        std::thread::sleep(Duration::from_millis(50));
        drop(task);
        assert!(
            stopped_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
            "the run stops with the backend"
        );
    }
}
