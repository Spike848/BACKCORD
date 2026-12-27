//! Bulk actions on many picked things, as one job: the messages picked
//! with Ctrl deleted, the people picked in voice moved, muted, deafened or
//! disconnected, and Voice Chat Utilities' "… All". Their steps go one at
//! a time, a little apart as suits what they do, but for people moved in
//! voice, who go together: up to four requests on their way at once, each
//! let out as Discord's own headers allow (`backcord_discord::limits`),
//! and all of them held while a 429 lasts. A 429 waits as long as
//! Discord asks and goes again, a failure of Discord's own or of the
//! network goes again after a growing pause, and nothing is dropped: each
//! step either goes or says why it didn't. A bot signed in deletes up to a
//! hundred recent messages of a server channel with Discord's bulk delete,
//! one at a time where Discord refuses it. Jobs asked for while one runs
//! wait their turn, but people moved, whose jobs have a turn of their own;
//! Stop ends the one going on and those waiting in its turn, at once: a step
//! not sent yet never is, and one on its way keeps its outcome.

use std::{
    collections::VecDeque,
    future::Future,
    sync::{
        OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

use super::{commands::NOT_DISCORD, render::sent_id, *};
use crate::chat::{MemberChange, NotificationChange, PacedKind, PacedStep};

/// How far apart a job's steps go beyond what Discord's limits ask: `gap`
/// and up to `jitter` more, at random; and the first pause after a
/// failure of Discord's own, doubled at each one after. With `together`
/// over 1, that many are on their way at once, with no gap but what
/// Discord's limits ask; and `quiet` is how long the job goes before it
/// says how far it is, so a short one shows no banner.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    pub gap: Duration,
    pub jitter: Duration,
    pub backoff: Duration,
    pub together: usize,
    pub quiet: Duration,
}

impl Pace {
    /// Deletions 350 to 600 ms apart, moves four at a time with no gap,
    /// other changes to members, and to servers' mutes, 300 to 450 ms.
    pub(super) const fn of(kind: PacedKind) -> Self {
        let (gap, jitter, together, quiet) = match kind {
            PacedKind::Delete => (350, 250, 1, 0),
            PacedKind::Move => (0, 0, 4, 1000),
            PacedKind::Members | PacedKind::Servers => (300, 150, 1, 0),
        };
        Self {
            together,
            quiet: Duration::from_millis(quiet),
            gap: Duration::from_millis(gap),
            jitter: Duration::from_millis(jitter),
            backoff: Duration::from_secs(1),
        }
    }

    /// Messages forwarded together, 300 to 450 ms apart.
    pub(super) const FORWARD: Self = Self {
        gap: Duration::from_millis(300),
        jitter: Duration::from_millis(150),
        backoff: Duration::from_secs(1),
        together: 1,
        quiet: Duration::ZERO,
    };

    /// The pause before the next step.
    pub(super) fn wait(&self) -> Duration {
        let jitter = u64::try_from(self.jitter.as_millis()).unwrap_or(0);
        self.gap + Duration::from_millis(rand::random_range(0..=jitter))
    }
}

/// How many 429s in a row a step waits out, and how many failures of
/// Discord's own or of the network it goes again after.
const RATE_TRIES: u32 = 12;
const TRANSIENT_TRIES: u32 = 4;

/// What a bulk delete may take at once, and how old a message it may
/// take: two weeks, less an hour for a clock that's off.
const BULK_MOST: usize = 100;
const BULK_AGE_MS: u64 = (14 * 24 - 1) * 3600 * 1000;

/// Why a step's request failed.
#[derive(Debug)]
pub(super) enum Failure {
    /// Discord asked to wait this long first.
    Wait(Duration),
    /// Discord failed on its side, or didn't answer: it may go later.
    Transient(String),
    /// Discord refused it; going again won't help.
    Refused(String),
}

/// What a failed request's error means for going again.
pub(super) fn classify(error: &anyhow::Error) -> Failure {
    if let Some(wait) = backcord_discord::api::slow_down(error) {
        return Failure::Wait(wait);
    }
    if backcord_discord::api::may_work_later(error) {
        return Failure::Transient(error.to_string());
    }
    Failure::Refused(error.to_string())
}

/// Sleeps `wait`, a quarter second at a time; false once `stopped`.
async fn pause(wait: Duration, stopped: &(dyn Fn() -> bool + Sync)) -> bool {
    let slice = Duration::from_millis(250);
    let mut left = wait;
    while !left.is_zero() {
        if stopped() {
            return false;
        }
        let now = left.min(slice);
        tokio::time::sleep(now).await;
        left -= now;
    }
    !stopped()
}

/// Sends a step's request until it goes: a 429 waits what Discord asks, a
/// failure of Discord's own or of the network goes again after
/// `pace.backoff`, doubled each time. Why it didn't go, or none when
/// `stopped` came first.
pub(super) async fn attempt<F, Fut>(
    pace: &Pace,
    stopped: &(dyn Fn() -> bool + Sync),
    mut once: F,
) -> Result<(), Option<String>>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<(), Failure>>,
{
    let (mut waits, mut tries) = (0, 0);
    loop {
        let answer = backcord_discord::unsent::unless_stopped(once(), stopped).await;
        let Some(answer) = answer else {
            return Err(None);
        };
        let wait = match answer {
            Ok(()) => return Ok(()),
            Err(Failure::Wait(wait)) if waits < RATE_TRIES => {
                waits += 1;
                tracing::info!(?wait, "Discord limited a bulk step; waiting it out");
                wait
            }
            Err(Failure::Transient(why)) if tries < TRANSIENT_TRIES => {
                tries += 1;
                tracing::info!(%why, tries, "a bulk step failed for now; going again");
                pace.backoff * 2u32.pow(tries - 1)
            }
            Err(Failure::Wait(_)) => {
                return Err(Some("Discord kept asking to slow down.".to_owned()));
            }
            Err(Failure::Transient(why) | Failure::Refused(why)) => return Err(Some(why)),
        };
        if !pause(wait, stopped).await {
            return Err(None);
        }
    }
}

/// What carries out a job's requests: Discord, or a test's stand-in.
pub(super) trait Doer {
    /// Whether Discord's bulk delete may be tried: a bot signed in.
    fn bulk(&self) -> bool;
    async fn delete(&self, channel: &str, id: &str, scrub: bool) -> Result<(), Failure>;
    async fn bulk_delete(&self, channel: &str, ids: &[String]) -> Result<(), Failure>;
    async fn member(&self, guild: &str, user: &str, change: MemberChange) -> Result<(), Failure>;
    async fn notify(&self, guild: &str, change: NotificationChange) -> Result<(), Failure>;
}

struct Live(Discord);

impl Doer for Live {
    fn bulk(&self) -> bool {
        self.0.bot_login()
    }

    async fn delete(&self, channel: &str, id: &str, scrub: bool) -> Result<(), Failure> {
        // Clean Delete: a dot in its place first, as a single deletion does.
        if scrub && let Err(error) = self.0.edit(channel, id, ".", None).await {
            tracing::debug!(
                error = format!("{error:#}"),
                "Clean Delete couldn't edit first"
            );
        }
        self.0
            .delete(channel, id)
            .await
            .map_err(|error| classify(&error))
    }

    async fn bulk_delete(&self, channel: &str, ids: &[String]) -> Result<(), Failure> {
        self.0
            .bulk_delete(channel, ids)
            .await
            .map_err(|error| classify(&error))
    }

    async fn member(&self, guild: &str, user: &str, change: MemberChange) -> Result<(), Failure> {
        let (result, what) = super::account::member_change(&self.0, guild, user, change).await;
        result.map_err(|error| match classify(&error) {
            Failure::Refused(why) => Failure::Refused(format!("Could not {what}: {why}")),
            other => other,
        })
    }

    async fn notify(&self, guild: &str, change: NotificationChange) -> Result<(), Failure> {
        self.0
            .change_notifications(
                guild,
                None,
                super::account::notification_change(change, None),
            )
            .await
            .map_err(|error| classify(&error))
    }
}

/// A job's steps as they go: one at a time, or a server channel's recent
/// messages deleted together.
#[derive(Debug)]
enum Batch {
    One(PacedStep),
    Bulk {
        channel: String,
        steps: Vec<PacedStep>,
    },
}

/// The channel and message ids of a deletion.
fn deletion(step: &PacedStep) -> Option<(&str, &str, &str)> {
    let PacedStep::Delete { room, item, .. } = step else {
        return None;
    };
    let (guild, channel) = discord::parse_room(room)?;
    Some((guild, channel, sent_id(item)?))
}

/// The batches `steps` go in: with `bulk`, each server channel's
/// messages newer than two weeks, not scrubbed first, a hundred at most
/// together; the rest one at a time, in order.
fn plan(steps: Vec<PacedStep>, bulk: bool, now_ms: u64) -> VecDeque<Batch> {
    let mut groups: Vec<(String, Vec<PacedStep>)> = Vec::new();
    let mut ones = Vec::new();
    for step in steps {
        let together = bulk
            && matches!(step, PacedStep::Delete { scrub: false, .. })
            && deletion(&step).is_some_and(|(guild, _, id)| {
                guild != discord::DM_GUILD
                    && now_ms.saturating_sub(backcord_discord::message::snowflake_ms(id))
                        < BULK_AGE_MS
            });
        let channel = deletion(&step).map(|(_, channel, _)| channel.to_owned());
        match channel.filter(|_| together) {
            Some(channel) => match groups.iter_mut().find(|(of, _)| *of == channel) {
                Some((_, group)) => group.push(step),
                None => groups.push((channel, vec![step])),
            },
            None => ones.push(Batch::One(step)),
        }
    }
    let mut batches = VecDeque::new();
    for (channel, group) in groups {
        let mut group = group.into_iter().peekable();
        while group.peek().is_some() {
            let mut chunk: Vec<PacedStep> = group.by_ref().take(BULK_MOST).collect();
            if chunk.len() == 1 {
                batches.extend(chunk.pop().map(Batch::One));
            } else {
                batches.push_back(Batch::Bulk {
                    channel: channel.clone(),
                    steps: chunk,
                });
            }
        }
    }
    batches.extend(ones);
    batches
}

/// What a job did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Report {
    pub done: usize,
    pub total: usize,
    pub failures: Vec<String>,
    pub stopped: bool,
}

/// Carries out one step.
async fn step<D: Doer>(doer: &D, step: &PacedStep) -> Result<(), Failure> {
    match step {
        PacedStep::Delete { scrub, .. } => match deletion(step) {
            Some((_, channel, id)) => doer.delete(channel, id, *scrub).await,
            None => Err(Failure::Refused(
                "That message isn't sent yet, so it can't be deleted.".to_owned(),
            )),
        },
        PacedStep::Member {
            server,
            user,
            change,
        } => match discord::parse_server(server) {
            Some(guild) => doer.member(guild, user, change.clone()).await,
            None => Err(Failure::Refused(NOT_DISCORD.to_owned())),
        },
        PacedStep::Notify { server, change } => match discord::parse_server(server) {
            Some(guild) => doer.notify(guild, *change).await,
            None => Err(Failure::Refused(NOT_DISCORD.to_owned())),
        },
    }
}

/// A duration in whole milliseconds.
fn millis(wait: Duration) -> u64 {
    u64::try_from(wait.as_millis()).unwrap_or(u64::MAX)
}

/// Carries out `steps` with `pace.together` of them on their way at once,
/// in order, each as soon as another ends. Discord's limits hold each
/// request back as its headers say; a 429 all the same holds every one not
/// sent yet for as long as it asks.
async fn run_together<D: Doer>(
    doer: &D,
    steps: Vec<PacedStep>,
    pace: Pace,
    stopped: &(dyn Fn() -> bool + Sync),
    went: &(dyn Fn(&PacedStep, bool, &Report) + Sync),
) -> Report {
    use futures_util::{StreamExt as _, stream::FuturesUnordered};
    let mut report = Report {
        total: steps.len(),
        ..Report::default()
    };
    let began = tokio::time::Instant::now();
    // Until when none goes, in milliseconds since `began`.
    let held = AtomicU64::new(0);
    let mut waiting = steps.into_iter().peekable();
    let mut flying = FuturesUnordered::new();
    loop {
        while !report.stopped && flying.len() < pace.together && waiting.peek().is_some() {
            if stopped() {
                report.stopped = true;
                break;
            }
            let Some(one) = waiting.next() else {
                break;
            };
            let held = &held;
            flying.push(async move {
                let result = attempt(&pace, stopped, || async {
                    loop {
                        let left = held
                            .load(Ordering::SeqCst)
                            .saturating_sub(millis(began.elapsed()));
                        if left == 0 {
                            break;
                        }
                        if !pause(Duration::from_millis(left), stopped).await {
                            // `attempt` sees the stop, and ends.
                            return Err(Failure::Wait(Duration::ZERO));
                        }
                    }
                    let result = step(doer, &one).await;
                    if let Err(Failure::Wait(wait)) = &result {
                        let until = millis(began.elapsed()).saturating_add(millis(*wait));
                        held.fetch_max(until, Ordering::SeqCst);
                    }
                    result
                })
                .await;
                (one, result)
            });
        }
        let Some((one, result)) = flying.next().await else {
            break;
        };
        match result {
            Ok(()) => {
                report.done += 1;
                went(&one, true, &report);
            }
            Err(None) => report.stopped = true,
            Err(Some(why)) => {
                tracing::warn!(%why, step = ?one, "a bulk step failed");
                report.failures.push(why);
                went(&one, false, &report);
            }
        }
    }
    report
}

/// Carries out `steps`, one batch at a time, `pace` apart, or several at
/// once where it says so, telling `went` of each step as it goes or fails,
/// with the counts so far.
pub(super) async fn run<D: Doer>(
    doer: &D,
    steps: Vec<PacedStep>,
    pace: Pace,
    now_ms: u64,
    stopped: &(dyn Fn() -> bool + Sync),
    went: &(dyn Fn(&PacedStep, bool, &Report) + Sync),
) -> Report {
    if pace.together > 1 {
        return run_together(doer, steps, pace, stopped, went).await;
    }
    let mut report = Report {
        total: steps.len(),
        ..Report::default()
    };
    let mut batches = plan(steps, doer.bulk(), now_ms);
    let mut first = true;
    while let Some(batch) = batches.pop_front() {
        if stopped() || (!first && !pause(pace.wait(), stopped).await) {
            report.stopped = true;
            break;
        }
        first = false;
        match batch {
            Batch::Bulk { channel, steps } => {
                let ids: Vec<String> = steps
                    .iter()
                    .filter_map(deletion)
                    .map(|(_, _, id)| id.to_owned())
                    .collect();
                match attempt(&pace, stopped, || doer.bulk_delete(&channel, &ids)).await {
                    Ok(()) => {
                        for step in &steps {
                            report.done += 1;
                            went(step, true, &report);
                        }
                    }
                    Err(None) => {
                        report.stopped = true;
                        break;
                    }
                    // Refused together: one at a time, as a person's would.
                    Err(Some(why)) => {
                        tracing::info!(%why, "a bulk delete was refused; one at a time");
                        for step in steps.into_iter().rev() {
                            batches.push_front(Batch::One(step));
                        }
                    }
                }
            }
            Batch::One(one) => match attempt(&pace, stopped, || step(doer, &one)).await {
                Ok(()) => {
                    report.done += 1;
                    went(&one, true, &report);
                }
                Err(None) => {
                    report.stopped = true;
                    break;
                }
                Err(Some(why)) => {
                    tracing::warn!(%why, step = ?one, "a bulk step failed");
                    report.failures.push(why);
                    went(&one, false, &report);
                }
            },
        }
    }
    report
}

/// Which turn a kind's jobs take: people moved have their own, so they
/// don't wait for hundreds of deletions.
fn lane(kind: PacedKind) -> usize {
    usize::from(kind == PacedKind::Move)
}

/// Raised by Stop, for each turn: a job of it started before it stops.
static EPOCHS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// Held by the job going on, which the others of its turn wait for.
fn turn(kind: PacedKind) -> &'static tokio::sync::Mutex<()> {
    static TURNS: OnceLock<[tokio::sync::Mutex<()>; 2]> = OnceLock::new();
    &TURNS.get_or_init(Default::default)[lane(kind)]
}

/// Stops the jobs that take `kind`'s turn.
fn stop(kind: PacedKind) {
    EPOCHS[lane(kind)].fetch_add(1, Ordering::SeqCst);
}

/// Stops every job, once the backend that ran them can hear no command.
pub(crate) fn stop_now() {
    stop(PacedKind::Delete);
    stop(PacedKind::Move);
}

/// Starts or stops a paced job, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    match command {
        Command::Discord(DiscordCommand::Paced { kind, steps }) => {
            start(kind, steps, discord, done, events);
            None
        }
        Command::Discord(DiscordCommand::StopPaced(kind)) => {
            stop(kind);
            None
        }
        command => Some(command),
    }
}

/// Carries out a job, telling the core how far it is, once it has gone on
/// for `pace.quiet`, and how it went.
async fn job<D: Doer>(
    doer: &D,
    kind: PacedKind,
    steps: Vec<PacedStep>,
    pace: Pace,
    stopped: &(dyn Fn() -> bool + Sync),
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    let total = steps.len();
    let began = tokio::time::Instant::now();
    let (gone, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let progress = || {
        let _ = events.send(Event::PacedProgress {
            kind,
            done: gone.load(Ordering::SeqCst),
            failed: failed.load(Ordering::SeqCst),
            total,
        });
    };
    let went = |step: &PacedStep, ok: bool, report: &Report| {
        if ok
            && let PacedStep::Delete { room, item, .. } = step
            && let Some(id) = sent_id(item)
        {
            let _ = done.send(Done::Deleted {
                room: room.clone(),
                id: id.to_owned(),
                result: Ok(()),
            });
        }
        gone.store(report.done, Ordering::SeqCst);
        failed.store(report.failures.len(), Ordering::SeqCst);
        if began.elapsed() >= pace.quiet {
            progress();
        }
    };
    // Its banner comes when the quiet ends, though no step ends then.
    let late = async {
        if !pace.quiet.is_zero() {
            tokio::time::sleep(pace.quiet).await;
            progress();
        }
        std::future::pending::<Report>().await
    };
    let now_ms = crate::clock::now_ms();
    let report = tokio::select! {
        report = run(doer, steps, pace, now_ms, stopped, &went) => report,
        report = late => report,
    };
    tracing::info!(
        ?kind,
        done = report.done,
        total = report.total,
        failed = report.failures.len(),
        stopped = report.stopped,
        "a paced bulk action ended"
    );
    let _ = events.send(Event::PacedDone {
        kind,
        done: report.done,
        total: report.total,
        failures: report.failures,
        stopped: report.stopped,
    });
}

fn start(
    kind: PacedKind,
    steps: Vec<PacedStep>,
    discord: Result<&Discord, &str>,
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    let total = steps.len();
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::PacedDone {
                kind,
                done: 0,
                total,
                failures: vec![why.to_owned()],
                stopped: false,
            });
            return;
        }
    };
    let raised = &EPOCHS[lane(kind)];
    let epoch = raised.load(Ordering::SeqCst);
    let (done, events) = (done.clone(), events.clone());
    tokio::spawn(async move {
        let _turn = turn(kind).lock().await;
        let stopped = || raised.load(Ordering::SeqCst) != epoch || events.is_closed();
        job(
            &Live(discord),
            kind,
            steps,
            Pace::of(kind),
            &stopped,
            &done,
            &events,
        )
        .await;
    });
}

#[cfg(test)]
mod tests;
