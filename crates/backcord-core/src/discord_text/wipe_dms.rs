//! Delete all DMs (`application/wipe_dms.rs`): goes through a run's chats,
//! [`LANES`] at once, as each chat has limits of its own, reading each one's
//! whole history and deleting this account's messages. Meanwhile it looks
//! for closed DMs among the channels read, and adds those it finds; the DMs
//! it must open to find come after, as Discord allows few of those. The
//! chats left are saved after each. A DM it opened is closed again.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use backcord_discord::{
    service::{Purged, Setback, setback},
    wipe_queue,
};

use super::*;
use crate::application::{WipeQueue, WipeReport, WipeTarget};

/// How many chats go at once. All together they keep within the requests
/// Discord allows an account (`Discord::sweep_own_messages`).
const LANES: usize = 20;
/// How often it says how it goes, at most.
const TELL: Duration = Duration::from_millis(250);
/// After how many channels looked at those left are saved.
const LOOKED: usize = 50;
/// How long it waits with no connection before going again, and how many
/// times in a row before it gives up until the next start.
const RETRY: Duration = Duration::from_secs(30);
const PATIENCE: u32 = 20;
/// How many times it tries to close a DM it opened, and how far apart.
const CLOSES: u32 = 5;
const CLOSE_RETRY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Stop {
    now: AtomicBool,
    /// Whether the chats left are forgotten.
    forget: AtomicBool,
}

impl Stop {
    fn asked(&self) -> bool {
        self.now.load(Ordering::Relaxed)
    }
}

/// The runs, the first going on and the others waiting for it to end: one
/// told to stop, as an account goes, ends only after its deletion.
static RUNS: Mutex<Vec<Arc<Stop>>> = Mutex::new(Vec::new());

fn runs() -> std::sync::MutexGuard<'static, Vec<Arc<Stop>>> {
    RUNS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts or stops Delete all DMs, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    match command {
        Command::Discord(DiscordCommand::WipeDms(queue)) => {
            start(*queue, discord, events);
            None
        }
        Command::Discord(DiscordCommand::StopWipeDms { user, keep }) => {
            // Forgotten at once: a run ends only after the wait it's in, and
            // BACKCORD closed meanwhile would go on with it at its start.
            let _file = file();
            for run in runs().iter() {
                if !keep {
                    run.forget.store(true, Ordering::Relaxed);
                }
                run.now.store(true, Ordering::Relaxed);
            }
            if !keep {
                wipe_queue::clear(&user);
            }
            None
        }
        command => Some(command),
    }
}

/// Held while the chats left are saved or forgotten, so a save under way
/// doesn't bring back those just forgotten.
fn file() -> std::sync::MutexGuard<'static, ()> {
    static FILE: Mutex<()> = Mutex::new(());
    FILE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn report(queue: &WipeQueue) -> WipeReport {
    WipeReport {
        run: queue.run,
        total: queue.total,
        done: queue.total.saturating_sub(queue.left.len()),
        looking: queue.look.as_ref().map_or(0, VecDeque::len),
        deleted: queue.deleted,
        kept: queue.kept,
        missed: queue.missed.clone(),
        ended: false,
        error: None,
    }
}

/// Saves the chats left, or forgets them once none are, unless Stop did.
fn save(queue: &WipeQueue, stop: &Stop) {
    let _file = file();
    if stop.forget.load(Ordering::Relaxed) {
        return;
    }
    let looked = queue.look.as_ref().is_some_and(VecDeque::is_empty);
    if queue.left.is_empty() && looked {
        wipe_queue::clear(&queue.user);
    } else if let Ok(kept) = serde_json::to_vec(queue) {
        wipe_queue::write(&queue.user, &kept);
    }
}

fn start(queue: WipeQueue, discord: Result<&Discord, &str>, events: &UnboundedSender<Event>) {
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            // It says it goes on at the next start.
            save(&queue, &Stop::default());
            let _ = events.send(Event::WipedDms(WipeReport {
                ended: true,
                error: Some(why.to_owned()),
                ..report(&queue)
            }));
            return;
        }
    };
    let stop = Arc::new(Stop::default());
    {
        // One still going on is one the window lost sight of, as when the
        // backend started again: this one takes over.
        let mut runs = runs();
        for run in runs.iter() {
            run.now.store(true, Ordering::Relaxed);
        }
        runs.push(stop.clone());
    }
    save(&queue, &stop);
    let events = events.clone();
    tokio::spawn(async move {
        while !stop.asked() && !runs().first().is_some_and(|run| Arc::ptr_eq(run, &stop)) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        // Its chats are one account's: with another's login it would delete
        // that one's messages.
        let own = discord.snapshots().borrow().user_id.as_deref() == Some(queue.user.as_str());
        let run = Arc::new(Run {
            discord,
            stop: stop.clone(),
            events,
            opening: tokio::sync::Mutex::new(()),
            state: Mutex::new(State {
                queue,
                ..State::default()
            }),
        });
        let mut lanes = tokio::task::JoinSet::new();
        if own {
            lanes.spawn({
                let run = run.clone();
                async move { run.look().await }
            });
            for _ in 0..LANES {
                let run = run.clone();
                lanes.spawn(async move { run.lane().await });
            }
        } else {
            run.fail("Another account is signed in.".into());
        }
        while lanes.join_next().await.is_some() {}
        runs().retain(|run| !Arc::ptr_eq(run, &stop));
        let state = run.state();
        save(&state.queue, &stop);
        // Told to forget the chats left, there's nothing to go on with.
        let error = state
            .failed
            .clone()
            .filter(|_| !stop.forget.load(Ordering::Relaxed));
        let queue = &state.queue;
        tracing::info!(
            deleted = queue.deleted,
            left = queue.left.len(),
            missed = queue.missed.len(),
            error,
            "Delete all DMs ended"
        );
        let _ = run.events.send(Event::WipedDms(WipeReport {
            ended: true,
            error,
            ..report(queue)
        }));
    });
}

/// How one chat went.
enum Went {
    Done,
    /// Discord refused it.
    Missed,
    Stopped,
    /// Discord kept failing on it, and why.
    Broken(String),
    /// The run can't go on, and why.
    Failed(String),
}

/// What a lane does next.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Chat(WipeTarget),
    /// Nothing until the closed DMs are looked for.
    Wait,
    End,
}

#[derive(Default)]
struct State {
    queue: WipeQueue,
    /// The chats the lanes are at.
    taken: Vec<WipeTarget>,
    /// The channels being gone through.
    sweeping: Vec<String>,
    /// The chat that ended last, when Discord kept failing on it.
    broken: Option<WipeTarget>,
    /// Why the run can't go on.
    failed: Option<String>,
    told: Option<tokio::time::Instant>,
}

impl State {
    fn next(&mut self) -> Next {
        // A DM found closed needn't be opened, so those to open wait.
        let looking = self.queue.look.as_ref().is_none_or(|look| !look.is_empty());
        let free = self.queue.left.iter().find(|target| {
            !self.taken.contains(target) && (!looking || matches!(target, WipeTarget::Channel(_)))
        });
        match free.cloned() {
            Some(target) => {
                self.taken.push(target.clone());
                Next::Chat(target)
            }
            None if looking => Next::Wait,
            None => Next::End,
        }
    }

    /// Adds a closed DM or group, with `person` for a DM.
    fn found(&mut self, channel: &str, person: Option<&str>) {
        let queue = &mut self.queue;
        if let Some(person) = person {
            let before = queue.left.len();
            queue
                .left
                .retain(|target| !matches!(target, WipeTarget::User(user) if user == person));
            queue.total -= before - queue.left.len();
        }
        let target = WipeTarget::Channel(channel.to_owned());
        if !queue.left.contains(&target) && !queue.seen.iter().any(|seen| seen == channel) {
            queue.left.push_back(target);
            queue.total += 1;
        }
    }

    /// Notes how a chat went; why the run can't go on, if so.
    fn end(&mut self, target: &WipeTarget, went: Went) -> Option<String> {
        self.taken.retain(|taken| taken != target);
        let queue = &mut self.queue;
        let broken = self.broken.take();
        match went {
            Went::Stopped => return None,
            Went::Failed(why) => return Some(why),
            Went::Done => {}
            Went::Missed => queue.missed.push(target.clone()),
            Went::Broken(why) => {
                // Two chats in a row: it's Discord, not them. Both wait for
                // the next time.
                if let Some(before) = broken {
                    queue.missed.retain(|missed| *missed != before);
                    queue.left.push_back(before);
                    return Some(why);
                }
                queue.missed.push(target.clone());
                self.broken = Some(target.clone());
            }
        }
        queue.left.retain(|left| left != target);
        None
    }
}

/// A run going on, which its lanes share.
struct Run {
    discord: Discord,
    stop: Arc<Stop>,
    events: UnboundedSender<Event>,
    /// Held to open a DM: one at a time, as they wait for Discord's limit.
    opening: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

impl Run {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says how it goes, if it's been a while or `now`.
    fn tell(&self, now: bool) {
        let mut state = self.state();
        if now || state.told.is_none_or(|told| told.elapsed() >= TELL) {
            state.told = Some(tokio::time::Instant::now());
            let _ = self.events.send(Event::WipedDms(report(&state.queue)));
        }
    }

    /// Ends the run early, keeping the chats left.
    fn fail(&self, why: String) {
        self.state().failed.get_or_insert(why);
        self.stop.now.store(true, Ordering::Relaxed);
    }

    /// Waits [`RETRY`], or until told to stop.
    async fn rest(&self) {
        let until = tokio::time::Instant::now() + RETRY;
        while !self.stop.asked() && tokio::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// Looks for closed DMs among the channels this account read.
    async fn look(&self) {
        let mut tries = 0;
        let mut looked = 0;
        while !self.stop.asked() {
            let next = {
                let state = self.state();
                match &state.queue.look {
                    None => None,
                    Some(look) => match look.front() {
                        Some(channel) => Some(channel.clone()),
                        None => break,
                    },
                }
            };
            let result = match &next {
                None => self.discord.unlisted_reads().await.map(|channels| {
                    self.state().queue.look = Some(channels.into());
                }),
                Some(channel) => {
                    self.discord
                        .unlisted_dm(channel, &self.stop.now)
                        .await
                        .map(|dm| {
                            let mut state = self.state();
                            if let Some(look) = &mut state.queue.look {
                                look.pop_front();
                            }
                            if let Some(dm) = dm {
                                let person = dm.recipients.first().filter(|_| !dm.group);
                                state.found(channel, person.map(String::as_str));
                            }
                        })
                }
            };
            let Err(error) = result else {
                tries = 0;
                looked += 1;
                if looked % LOOKED == 0 {
                    save(&self.state().queue, &self.stop);
                }
                self.tell(false);
                continue;
            };
            tries += 1;
            if tries > PATIENCE || setback(&error) == Setback::Account {
                self.fail(error.to_string());
                return;
            }
            self.rest().await;
        }
        save(&self.state().queue, &self.stop);
        self.tell(true);
    }

    /// Goes through chats until none are left.
    async fn lane(&self) {
        while !self.stop.asked() {
            let next = self.state().next();
            let target = match next {
                Next::Chat(target) => target,
                Next::Wait => {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                Next::End => return,
            };
            let went = self.chat(&target).await;
            let failed = {
                let mut state = self.state();
                let failed = state.end(&target, went);
                save(&state.queue, &self.stop);
                failed
            };
            if let Some(why) = failed {
                self.fail(why);
            }
            self.tell(true);
        }
    }

    /// Goes through one chat, again after a while when the connection fails.
    async fn chat(&self, target: &WipeTarget) -> Went {
        let mut tries = 0;
        let went = loop {
            if self.stop.asked() {
                break Went::Stopped;
            }
            let deleted = AtomicU32::new(0);
            let error = match self.attempt(target, &deleted).await {
                Ok(()) if self.stop.asked() => break Went::Stopped,
                Ok(()) => break Went::Done,
                // Another lane may have ended the run: this chat stays with
                // those left, rather than counting as broken too.
                Err(_) if self.stop.asked() => break Went::Stopped,
                Err(error) => error,
            };
            if deleted.into_inner() > 0 {
                tries = 0;
            }
            let why = setback(&error);
            match why {
                Setback::Chat => {
                    tracing::warn!(error = format!("{error:#}"), "a DM refused to be cleared");
                    break Went::Missed;
                }
                Setback::Account => break Went::Failed(error.to_string()),
                Setback::Server | Setback::Later => {
                    tries += 1;
                    if tries > PATIENCE {
                        break if why == Setback::Server {
                            Went::Broken(error.to_string())
                        } else {
                            Went::Failed(error.to_string())
                        };
                    }
                    self.rest().await;
                }
            }
        };
        if let WipeTarget::User(user) = target
            && let Some(channel) = self.opened(user)
        {
            let closed = close(&self.discord, &channel).await;
            // A chat gone on with later closes it then; done with, it stays.
            if closed || matches!(went, Went::Done | Went::Missed | Went::Broken(_)) {
                self.state().queue.opened.retain(|(of, _)| of != user);
            }
        }
        went
    }

    /// The DM the run opened with `user`, if it did.
    fn opened(&self, user: &str) -> Option<String> {
        let state = self.state();
        let mut opened = state.queue.opened.iter();
        opened
            .find(|(of, _)| of == user)
            .map(|(_, channel)| channel.clone())
    }

    /// Goes through one chat once; `deleted` counts as it goes.
    async fn attempt(&self, target: &WipeTarget, deleted: &AtomicU32) -> anyhow::Result<()> {
        let channel = match target {
            WipeTarget::Channel(channel) => channel.clone(),
            WipeTarget::User(user) => match self.opened(user) {
                Some(channel) => channel,
                None => {
                    let _turn = self.opening.lock().await;
                    let dm = self.discord.dm_to_wipe(user, &self.stop.now).await?;
                    let Some((channel, new)) = dm else {
                        return Ok(());
                    };
                    if new {
                        // Saved at once: closed meanwhile, BACKCORD still
                        // closes the DM once it goes on.
                        let mut state = self.state();
                        state.queue.opened.push((user.clone(), channel.clone()));
                        save(&state.queue, &self.stop);
                    }
                    channel
                }
            },
        };
        // Two chats may be one channel, as a data package's DM and its
        // person: the second waits for the first, rather than both deleting
        // the same messages.
        loop {
            {
                let mut state = self.state();
                if state.queue.seen.contains(&channel) {
                    return Ok(());
                }
                if !state.sweeping.contains(&channel) {
                    state.sweeping.push(channel.clone());
                    break;
                }
            }
            if self.stop.asked() {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let progress = |done: Purged| {
            let before = deleted.swap(done.deleted, Ordering::Relaxed);
            self.state().queue.deleted += done.deleted - before;
            self.tell(false);
        };
        let done = self
            .discord
            .sweep_own_messages(&channel, &self.stop.now, &progress)
            .await;
        let mut state = self.state();
        state.sweeping.retain(|sweeping| *sweeping != channel);
        let done = done?;
        // A chat stopped halfway is read again later, and those it kept are
        // counted then.
        if !self.stop.asked() {
            state.queue.kept += done.skipped;
            state.queue.seen.push(channel);
        }
        Ok(())
    }
}

/// Closes a DM the run opened; whether it's closed.
async fn close(discord: &Discord, channel: &str) -> bool {
    for attempt in 1..=CLOSES {
        match discord.close_dm(channel).await {
            Ok(()) => return true,
            Err(error) => {
                tracing::debug!(error = format!("{error:#}"), "could not close a DM again");
                if setback(&error) == Setback::Chat {
                    return true;
                }
            }
        }
        if attempt < CLOSES {
            tokio::time::sleep(CLOSE_RETRY).await;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: &str) -> WipeTarget {
        WipeTarget::Channel(id.into())
    }

    fn user(id: &str) -> WipeTarget {
        WipeTarget::User(id.into())
    }

    fn state(left: &[WipeTarget]) -> State {
        State {
            queue: WipeQueue {
                total: left.len(),
                left: left.iter().cloned().collect(),
                ..WipeQueue::default()
            },
            ..State::default()
        }
    }

    #[test]
    fn lanes_take_a_chat_each_and_open_dms_only_after_looking() {
        let mut state = state(&[user("7"), channel("30"), channel("31")]);
        assert_eq!(state.next(), Next::Chat(channel("30")));
        assert_eq!(state.next(), Next::Chat(channel("31")));
        assert_eq!(state.next(), Next::Wait, "the closed DMs aren't known yet");
        state.queue.look = Some(VecDeque::from(["90".to_owned()]));
        assert_eq!(state.next(), Next::Wait);
        // The DM with 7, found closed, needn't be opened.
        state.found("90", Some("7"));
        state.found("90", Some("7"));
        state.found("30", None);
        assert_eq!(
            state.queue.left,
            [channel("30"), channel("31"), channel("90")]
        );
        assert_eq!(state.queue.total, 3);
        assert_eq!(state.next(), Next::Chat(channel("90")));
        state.queue.look = Some(VecDeque::new());
        assert_eq!(state.next(), Next::End);
        state.queue.left.push_back(user("8"));
        assert_eq!(state.next(), Next::Chat(user("8")));
    }

    #[test]
    fn a_chat_stays_until_it_ends_and_two_broken_in_a_row_stop_the_run() {
        let chats = ["1", "2", "3", "4", "5"].map(channel);
        let mut state = state(&chats);
        assert_eq!(state.end(&chats[0], Went::Stopped), None);
        assert_eq!(state.queue.left.len(), 5, "gone on with later");
        assert_eq!(state.end(&chats[0], Went::Broken("500".into())), None);
        assert_eq!(state.end(&chats[1], Went::Done), None);
        assert_eq!(state.end(&chats[2], Went::Broken("500".into())), None);
        assert_eq!(
            state.end(&chats[3], Went::Broken("500".into())),
            Some("500".to_owned())
        );
        assert_eq!(state.queue.missed, [chats[0].clone()]);
        assert_eq!(
            state.queue.left,
            [chats[3].clone(), chats[4].clone(), chats[2].clone()]
        );
    }
}
