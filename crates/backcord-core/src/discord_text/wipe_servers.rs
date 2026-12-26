//! Delete my messages in servers (`application/wipe_servers.rs`): counts
//! what a plan would delete, and goes through a run's servers one at a
//! time, as a server's search and deletions share its limits
//! (`Discord::delete_own_matching`). The servers left are saved after each.

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use backcord_discord::{
    own_filter::OwnFilter,
    search::snowflake,
    service::{AnotherAccount, OwnCount, OwnDone, Setback, StillIndexing, setback},
    wipe_queue::{Files, Job},
};

use super::{
    delete_all::{claim, release},
    wipe_runs::{Runs, Stop, Turn},
    *,
};
use crate::application::{
    CountedServer, MissedWhy, ServerCounts, ServerFilter, ServerMiss, ServerPlan, ServerQueue,
    ServerReport, WIPE_ELSEWHERE,
};

/// How often it says how it goes, at most.
const TELL: Duration = Duration::from_millis(250);
/// How long it waits with no connection before going again, and how many
/// times in a row before it gives up until the next start.
const RETRY: Duration = Duration::from_secs(30);
const PATIENCE: u32 = 20;

static RUNS: Runs = Runs::new(Files::of(Job::Servers));

/// What stops the count going on.
static COUNT: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Stops the count going on, and notes what stops the `next` one.
fn stop_count(next: Option<Arc<AtomicBool>>) {
    let mut count = COUNT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(last) = std::mem::replace(&mut *count, next) {
        last.store(true, Ordering::Relaxed);
    }
}

/// Stops the count going on, from the core itself.
pub(crate) fn end_count() {
    stop_count(None);
}

/// Stops the runs, from the core itself, and unless `keep` forgets what
/// `user`'s has left.
pub(crate) fn stop(user: &str, keep: bool) {
    RUNS.stop(user, keep);
}

/// Counts, starts or stops, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    match command {
        Command::Discord(DiscordCommand::CountInServers { ask, plan }) => {
            count(ask, *plan, discord, events);
            None
        }
        Command::Discord(DiscordCommand::StopCountInServers) => {
            stop_count(None);
            None
        }
        Command::Discord(DiscordCommand::WipeServers(queue)) => {
            start(*queue, discord, events);
            None
        }
        Command::Discord(DiscordCommand::StopWipeServers { user, keep }) => {
            stop(&user, keep);
            None
        }
        command => Some(command),
    }
}

/// What to look for in a server whose first message to stay is
/// `before_id`: this computer's clock may only leave more, never less.
fn own_filter(filter: &ServerFilter, before_id: u64) -> OwnFilter {
    OwnFilter {
        min_id: filter.from_ms.map(snowflake),
        max_id: snowflake(filter.before_ms).min(before_id),
        words: filter.words.clone(),
        files: filter.files,
        links: filter.links,
        skip_pinned: filter.skip_pinned,
    }
}

fn miss(server: &str, why: MissedWhy) -> ServerMiss {
    ServerMiss {
        server: server.to_owned(),
        channels: Vec::new(),
        messages: 0,
        why,
    }
}

/// Adds what a server's search `found`; why it's left out, if it is. The
/// run takes only servers with a message found, as that one says where the
/// count ended.
fn tally(counts: &mut ServerCounts, server: &str, found: OwnCount) -> Option<MissedWhy> {
    match found.newest {
        Some(newest) => {
            counts.messages = counts.messages.saturating_add(found.messages);
            counts.incomplete |= found.incomplete;
            counts.counted.push(CountedServer {
                server: server.to_owned(),
                before_id: newest.saturating_add(1),
            });
            None
        }
        None if found.incomplete || found.messages > 0 => Some(MissedWhy::Indexing),
        None => None,
    }
}

/// Counts the messages `plan` takes, a server after another.
fn count(
    ask: u64,
    plan: ServerPlan,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let mut counts = ServerCounts {
        ask,
        ..ServerCounts::default()
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            counts.ended = true;
            counts.error = Some(why.to_owned());
            let _ = events.send(Event::CountedInServers(counts));
            return;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    stop_count(Some(stop.clone()));
    let events = events.clone();
    tokio::spawn(async move {
        // The search's newest hit bounds the run, not this filter.
        let filter = own_filter(&plan.filter, u64::MAX);
        for server in &plan.servers {
            let missed = match discord::parse_server(server) {
                None => Some(MissedWhy::Refused),
                Some(guild) => match discord.count_own(guild, &plan.user, &filter, &stop).await {
                    Ok(Some(found)) => tally(&mut counts, server, found),
                    Ok(None) => return,
                    Err(error) if error.is::<StillIndexing>() => Some(MissedWhy::Indexing),
                    Err(error) => match setback(&error) {
                        Setback::Chat => Some(MissedWhy::Refused),
                        Setback::Server => Some(MissedWhy::Failing),
                        Setback::Account | Setback::Later => {
                            counts.error = Some(error.to_string());
                            break;
                        }
                    },
                },
            };
            counts.missed.extend(missed.map(|why| miss(server, why)));
            counts.done += 1;
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let _ = events.send(Event::CountedInServers(counts.clone()));
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
        counts.ended = true;
        let _ = events.send(Event::CountedInServers(counts));
    });
}

fn report(queue: &ServerQueue) -> ServerReport {
    ServerReport {
        run: queue.run,
        total: queue.total,
        done: queue.total.saturating_sub(queue.left.len()),
        deleted: queue.deleted,
        refused: queue.refused,
        missed: queue.missed.clone(),
        ended: false,
        stopped: false,
        error: None,
    }
}

/// Saves the servers left, or forgets the run once none are.
fn save(queue: &ServerQueue, stop: &Stop) {
    RUNS.save(
        &queue.user,
        Some(queue).filter(|queue| !queue.left.is_empty()),
        stop,
    );
}

fn start(queue: ServerQueue, discord: Result<&Discord, &str>, events: &UnboundedSender<Event>) {
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            // It says it goes on at the next start.
            RUNS.postpone(&queue.user, &queue, queue.resumed);
            let _ = events.send(Event::WipedServers(ServerReport {
                ended: true,
                error: Some(why.to_owned()),
                ..report(&queue)
            }));
            return;
        }
    };
    let stop = RUNS.join();
    let events = events.clone();
    tokio::spawn(async move {
        let turn = RUNS.turn(&queue.user, &stop).await;
        let Turn::Here(held) = turn else {
            RUNS.leave(&stop);
            let _ = events.send(Event::WipedServers(ServerReport {
                ended: true,
                stopped: stop.told(),
                error: matches!(turn, Turn::Elsewhere).then(|| WIPE_ELSEWHERE.to_owned()),
                ..report(&queue)
            }));
            return;
        };
        RUNS.begin(&queue.user, &queue, queue.resumed, &stop);
        if !stop.asked() {
            let _ = events.send(Event::WipedServers(report(&queue)));
        }
        let watch = tokio::spawn(RUNS.watch(queue.user.clone(), stop.clone()));
        let run = Run {
            discord,
            stop: stop.clone(),
            events,
            state: Mutex::new(State {
                queue,
                ..State::default()
            }),
        };
        let failed = run.go().await;
        watch.abort();
        let state = run.state();
        // Saved before the next run may go, which reads or writes the same.
        save(&state.queue, &stop);
        RUNS.leave(&stop);
        drop(held);
        // Told to stop, there's nothing to go on with, or not now.
        let error = failed.filter(|_| !stop.told());
        let queue = &state.queue;
        tracing::info!(
            deleted = queue.deleted,
            left = queue.left.len(),
            missed = queue.missed.len(),
            error,
            "Delete my messages in servers ended"
        );
        let _ = run.events.send(Event::WipedServers(ServerReport {
            ended: true,
            stopped: stop.told(),
            error,
            ..report(queue)
        }));
    });
}

/// How one server went.
enum Went {
    Done(OwnDone),
    Missed(MissedWhy),
    Stopped,
    /// Discord kept failing on it, and why.
    Broken(String),
    /// The run can't go on, and why.
    Failed(String),
}

#[derive(Default)]
struct State {
    queue: ServerQueue,
    /// The server that ended last, when Discord kept failing on it.
    broken: Option<CountedServer>,
    told: Option<tokio::time::Instant>,
}

impl State {
    /// Notes how a server went; why the run can't go on, if so.
    fn end(&mut self, ended: &CountedServer, went: Went) -> Option<String> {
        let queue = &mut self.queue;
        let server = ended.server.as_str();
        let broken = self.broken.take();
        match went {
            Went::Stopped => return None,
            Went::Failed(why) => return Some(why),
            Went::Done(done) => {
                queue.refused = queue.refused.saturating_add(done.refused);
                if done.refused > 0 {
                    queue.missed.push(ServerMiss {
                        channels: done.refused_in,
                        messages: done.refused,
                        ..miss(server, MissedWhy::Messages)
                    });
                }
                if done.incomplete {
                    queue.missed.push(miss(server, MissedWhy::Incomplete));
                }
            }
            Went::Missed(why) => queue.missed.push(miss(server, why)),
            Went::Broken(why) => {
                // Two servers in a row: it's Discord, not them. Both wait
                // for the next time.
                if let Some(before) = broken {
                    queue.missed.retain(|missed| {
                        missed.server != before.server || missed.why != MissedWhy::Failing
                    });
                    queue.left.push_back(before);
                    return Some(why);
                }
                queue.missed.push(miss(server, MissedWhy::Failing));
                self.broken = Some(ended.clone());
            }
        }
        queue.left.retain(|left| left.server != server);
        None
    }
}

/// A run going on.
struct Run {
    discord: Discord,
    stop: Arc<Stop>,
    events: UnboundedSender<Event>,
    state: Mutex<State>,
}

impl Run {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Goes through the servers until none are left or it's told to stop;
    /// why it couldn't go on, if so.
    async fn go(&self) -> Option<String> {
        loop {
            let (user, next) = {
                let state = self.state();
                (state.queue.user.clone(), state.queue.left.front().cloned())
            };
            // Another window may have stopped it since the last one.
            RUNS.look(&user, &self.stop);
            if self.stop.asked() {
                return None;
            }
            let server = next?;
            let went = self.server(&server).await;
            let mut state = self.state();
            if let Some(why) = state.end(&server, went) {
                return Some(why);
            }
            save(&state.queue, &self.stop);
            state.told = Some(tokio::time::Instant::now());
            let _ = self.events.send(Event::WipedServers(report(&state.queue)));
        }
    }

    /// Goes through one server, unless another deletion is at it.
    async fn server(&self, counted: &CountedServer) -> Went {
        let server = counted.server.as_str();
        let Some(guild) = discord::parse_server(server) else {
            return Went::Missed(MissedWhy::Refused);
        };
        if !claim(server, &self.stop.now) {
            return Went::Missed(MissedWhy::Busy);
        }
        let went = self.tries(guild, counted.before_id).await;
        release(server);
        went
    }

    /// Goes through one server, again after a while when the connection
    /// fails.
    async fn tries(&self, guild: &str, before_id: u64) -> Went {
        let (user, filter) = {
            let state = self.state();
            (
                state.queue.user.clone(),
                own_filter(&state.queue.filter, before_id),
            )
        };
        let mut tries = 0;
        loop {
            if self.stop.asked() {
                return Went::Stopped;
            }
            let so_far = AtomicU32::new(0);
            let progress = |deleted: u32| {
                let before = so_far.swap(deleted, Ordering::Relaxed);
                self.deleted(deleted.saturating_sub(before));
            };
            let result = self
                .discord
                .delete_own_matching(guild, &user, &filter, &self.stop.now, &progress)
                .await;
            // Told to stop, it's gone through again later, whole.
            if self.stop.asked() {
                return Went::Stopped;
            }
            let error = match result {
                Ok(done) => return Went::Done(done),
                Err(error) => error,
            };
            if so_far.load(Ordering::Relaxed) > 0 {
                tries = 0;
            }
            if error.is::<AnotherAccount>() {
                return Went::Failed(error.to_string());
            }
            if error.is::<StillIndexing>() {
                return Went::Missed(MissedWhy::Indexing);
            }
            let why = setback(&error);
            match why {
                Setback::Chat => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "a server refused to be cleared"
                    );
                    return Went::Missed(MissedWhy::Refused);
                }
                Setback::Account => return Went::Failed(error.to_string()),
                Setback::Server | Setback::Later => {
                    tries += 1;
                    if tries > PATIENCE {
                        return if why == Setback::Server {
                            Went::Broken(error.to_string())
                        } else {
                            Went::Failed(error.to_string())
                        };
                    }
                    self.rest().await;
                }
            }
        }
    }

    /// Counts `more` deleted, and says so if it's been a while.
    fn deleted(&self, more: u32) {
        let mut state = self.state();
        state.queue.deleted = state.queue.deleted.saturating_add(more);
        if state.told.is_none_or(|told| told.elapsed() >= TELL) {
            state.told = Some(tokio::time::Instant::now());
            let _ = self.events.send(Event::WipedServers(report(&state.queue)));
        }
    }

    /// Waits [`RETRY`], or until told to stop.
    async fn rest(&self) {
        let until = tokio::time::Instant::now() + RETRY;
        while !self.stop.asked() && tokio::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(id: &str) -> CountedServer {
        CountedServer {
            server: id.into(),
            before_id: 9,
        }
    }

    fn state(left: &[&str]) -> State {
        State {
            queue: ServerQueue {
                total: left.len(),
                left: left.iter().map(|id| server(id)).collect(),
                ..ServerQueue::default()
            },
            ..State::default()
        }
    }

    fn left(state: &State) -> Vec<&str> {
        state
            .queue
            .left
            .iter()
            .map(|left| left.server.as_str())
            .collect()
    }

    #[test]
    fn a_refused_server_is_named_and_the_rest_go_on() {
        let mut state = state(&["a", "b", "c"]);
        assert_eq!(
            state.end(&server("a"), Went::Missed(MissedWhy::Refused)),
            None
        );
        let done = OwnDone {
            deleted: 4,
            refused: 2,
            refused_in: vec!["11".into()],
            ..OwnDone::default()
        };
        assert_eq!(state.end(&server("b"), Went::Done(done)), None);
        assert_eq!(left(&state), ["c"]);
        assert_eq!(state.queue.refused, 2);
        let messages = ServerMiss {
            channels: vec!["11".into()],
            messages: 2,
            ..miss("b", MissedWhy::Messages)
        };
        assert_eq!(
            state.queue.missed,
            [miss("a", MissedWhy::Refused), messages]
        );
        // Stopped halfway, or with another account: it stays.
        assert_eq!(state.end(&server("c"), Went::Stopped), None);
        assert_eq!(
            state.end(&server("c"), Went::Failed("no".into())),
            Some("no".to_owned())
        );
        assert_eq!(left(&state), ["c"]);
    }

    #[test]
    fn two_broken_servers_in_a_row_pause_the_run_and_both_stay() {
        let mut state = state(&["a", "b", "c", "d"]);
        assert_eq!(state.end(&server("a"), Went::Broken("500".into())), None);
        assert_eq!(
            state.end(&server("b"), Went::Done(OwnDone::default())),
            None
        );
        assert_eq!(state.end(&server("c"), Went::Broken("500".into())), None);
        assert_eq!(
            state.end(&server("d"), Went::Broken("500".into())),
            Some("500".to_owned())
        );
        assert_eq!(state.queue.missed, [miss("a", MissedWhy::Failing)]);
        assert_eq!(left(&state), ["d", "c"]);
    }

    #[test]
    fn a_server_being_cleared_is_not_taken_twice() {
        let server = "test:wipe-servers-claim";
        let stop = Stop::default();
        assert!(claim(server, &stop.now));
        assert!(!claim(server, &stop.now));
        release(server);
        assert!(claim(server, &stop.now));
        release(server);
    }

    #[test]
    fn days_become_the_ids_made_in_them() {
        let filter = own_filter(
            &ServerFilter {
                from_ms: Some(1_600_000_000_000),
                before_ms: 1_600_000_000_001,
                skip_pinned: true,
                ..ServerFilter::default()
            },
            u64::MAX,
        );
        let (min, max) = (filter.min_id.unwrap(), filter.max_id);
        assert_eq!(max - min, 1 << 22);
        assert!(filter.skip_pinned);
    }

    /// A computer whose clock runs ahead counted, then more was written:
    /// what's newer than the count's newest stays.
    #[test]
    fn a_fast_clock_reaches_nothing_sent_after_the_count() {
        let mut counts = ServerCounts::default();
        let newest = snowflake(1_600_000_000_000);
        let found = OwnCount {
            messages: 3,
            incomplete: false,
            newest: Some(newest),
        };
        assert_eq!(tally(&mut counts, "a", found), None);
        let an_hour_on = ServerFilter {
            before_ms: 1_600_003_600_000,
            ..ServerFilter::default()
        };
        let filter = own_filter(&an_hour_on, counts.counted[0].before_id);
        assert_eq!(filter.max_id, newest + 1);
        // A last day picked before it still holds.
        let earlier = ServerFilter {
            before_ms: 1_500_000_000_000,
            ..ServerFilter::default()
        };
        assert_eq!(
            own_filter(&earlier, newest + 1).max_id,
            snowflake(1_500_000_000_000)
        );
    }

    #[test]
    fn a_server_not_counted_is_left_out() {
        let mut counts = ServerCounts::default();
        let found = |messages, incomplete| OwnCount {
            messages,
            incomplete,
            newest: None,
        };
        assert_eq!(
            tally(&mut counts, "a", found(0, true)),
            Some(MissedWhy::Indexing)
        );
        assert_eq!(
            tally(&mut counts, "b", found(4, false)),
            Some(MissedWhy::Indexing)
        );
        assert_eq!(tally(&mut counts, "c", found(0, false)), None);
        assert!(counts.counted.is_empty() && counts.messages == 0);
    }

    /// Stop reaches the run with no backend to carry its command.
    #[test]
    fn stop_reaches_a_run_from_the_core_itself() {
        use crate::application::{Action, Application, ServerWipeInput, ServersRun};
        let stop = RUNS.join();
        let mut app = Application::default();
        app.state.wipe_servers.run = Some(ServersRun {
            user: "1".into(),
            ..ServersRun::default()
        });
        // What it sends goes nowhere.
        drop(app.dispatch(Action::WipeServers(ServerWipeInput::Stop)));
        assert!(stop.told());
        RUNS.leave(&stop);
    }
}
