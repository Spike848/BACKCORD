//! Bulk actions on many picked things, as one job: the messages picked
//! with Ctrl deleted, the people picked in voice moved, muted, deafened or
//! disconnected, and Voice Chat Utilities' "… All". Their steps go one at
//! a time, a little apart as suits what they do, but for people moved in
//! voice, who go together, however many they are ([`run_moves`]): as many
//! requests on their way at once as Discord's own headers say may go
//! (`backcord_discord::limits`), and all of them held while a 429 or a lost
//! connection lasts. A 429 waits as long as
//! Discord asks and goes again, a failure of Discord's own or of the
//! network goes again after a growing pause, and nothing is dropped: each
//! step either goes or says why it didn't. A bot signed in deletes up to a
//! hundred recent messages of a server channel with Discord's bulk delete,
//! one at a time where Discord refuses it. Jobs asked for while one runs
//! wait their turn, but people moved, whose jobs have a turn of their own
//! and join the one going on;
//! Stop ends the one going on and those waiting in its turn, at once: a step
//! not sent yet never is, and one on its way keeps its outcome.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    future::Future,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

use backcord_discord::limits::Room;
use tokio::time::Instant;

use super::{commands::NOT_DISCORD, render::sent_id, *};
use crate::{
    application::{copied_rights, same_rights},
    chat::{ChannelOverwrite, MemberChange, NotificationChange, PacedKind, PacedStep},
};

/// How far apart a job's steps go beyond what Discord's limits ask: `gap`
/// and up to `jitter` more, at random; and the first pause after a
/// failure of Discord's own, doubled at each one after. With `together`
/// over 1, that many are on their way at once until Discord tells of its
/// limit, then as many as that lets go, up to [`MOST_TOGETHER`], with no
/// gap; `waits` is how many 429s a step waits out, all of them with none, as
/// a job with a Stop does; `patience` is how long a move may go unanswered
/// before it goes again; and `quiet` is how long the job goes before it
/// says how far it is, so a short one shows no banner.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    pub gap: Duration,
    pub jitter: Duration,
    pub backoff: Duration,
    pub together: usize,
    pub quiet: Duration,
    pub waits: Option<u32>,
    pub patience: Duration,
}

impl Pace {
    /// Deletions 350 to 600 ms apart, moves as many at a time as Discord
    /// lets go, four until it says, with no gap,
    /// other changes to members, and to servers' mutes, 300 to 450 ms,
    /// channels' permissions 500 to 750 ms.
    pub(super) const fn of(kind: PacedKind) -> Self {
        let (gap, jitter, together, quiet) = match kind {
            PacedKind::Delete => (350, 250, 1, 0),
            PacedKind::Move => (0, 0, 4, 1000),
            PacedKind::Members | PacedKind::Servers => (300, 150, 1, 0),
            PacedKind::Channels => (500, 250, 1, 0),
        };
        Self {
            together,
            waits: None,
            patience: PATIENCE,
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
        waits: Some(12),
        patience: PATIENCE,
    };

    /// The pause before the next step.
    pub(super) fn wait(&self) -> Duration {
        let jitter = u64::try_from(self.jitter.as_millis()).unwrap_or(0);
        self.gap + Duration::from_millis(rand::random_range(0..=jitter))
    }
}

/// How many failures of Discord's own or of the network a step goes again
/// after; people moved wait for the network however long it's gone.
const TRANSIENT_TRIES: u32 = 4;

/// How long a move waits for its answer: far longer than any takes, and
/// short enough that one never answered doesn't keep Stop from ending the
/// job. Moved already or not, asking again does the same.
const PATIENCE: Duration = Duration::from_secs(15);

/// The least a 429 is waited out, should Discord ask for no time at all.
const LEAST_WAIT: Duration = Duration::from_millis(20);

/// The most people moved at once, however many Discord would let go: they
/// share one HTTP/2 connection.
const MOST_TOGETHER: usize = 16;

/// What a bulk delete may take at once, and how old a message it may
/// take: two weeks, less an hour for a clock that's off.
const BULK_MOST: usize = 100;
const BULK_AGE_MS: u64 = (14 * 24 - 1) * 3600 * 1000;

/// Why a step's request failed.
#[derive(Debug)]
pub(super) enum Failure {
    /// Discord asked to wait this long first.
    Wait(Duration),
    /// BACKCORD asks nothing for this long, as Discord refused too many of
    /// its requests: with the words that say so, for what no Stop can end.
    Rest(Duration, String),
    /// Discord failed on its side: it may go later.
    Transient(String),
    /// Discord wasn't reached, or didn't answer.
    Lost(String),
    /// Whom to move isn't in voice.
    Gone(String),
    /// Discord refused it; going again won't help.
    Refused(String),
}

/// Discord's code for a change in voice to someone who isn't there.
const NOT_IN_VOICE: u64 = 40032;

/// What a failed request's error means for going again.
pub(super) fn classify(error: &anyhow::Error) -> Failure {
    use backcord_discord::api;
    if let Some(wait) = api::slow_down(error) {
        return Failure::Wait(wait);
    }
    let why = error.to_string();
    if let Some(wait) = api::resting(error) {
        return Failure::Rest(wait, why);
    }
    if api::may_work_later(error) {
        return match api::lost(error) {
            Some(_) => Failure::Lost(why),
            None => Failure::Transient(why),
        };
    }
    match api::code(error) {
        Some(NOT_IN_VOICE) => Failure::Gone(why),
        _ => Failure::Refused(why),
    }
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
            Err(Failure::Wait(wait)) if pace.waits.is_none_or(|most| waits < most) => {
                waits += 1;
                tracing::info!(?wait, "Discord limited a bulk step; waiting it out");
                wait.max(LEAST_WAIT)
            }
            Err(Failure::Rest(wait, _)) if pace.waits.is_none() => {
                tracing::info!(?wait, "too many refused lately; a bulk step waits");
                wait.max(LEAST_WAIT)
            }
            Err(Failure::Transient(why) | Failure::Lost(why)) if tries < TRANSIENT_TRIES => {
                tries += 1;
                tracing::info!(%why, tries, "a bulk step failed for now; going again");
                pace.backoff * 2u32.pow(tries - 1)
            }
            Err(Failure::Wait(_)) => {
                return Err(Some("Discord kept asking to slow down.".to_owned()));
            }
            Err(
                Failure::Rest(_, why)
                | Failure::Transient(why)
                | Failure::Lost(why)
                | Failure::Gone(why)
                | Failure::Refused(why),
            ) => return Err(Some(why)),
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
    /// Gives a channel `rights`, alone with `replace`; no request where it
    /// has them already. With `expects`, only over those.
    async fn rights(
        &self,
        guild: &str,
        channel: &str,
        rights: &[ChannelOverwrite],
        replace: bool,
        expects: Option<&[ChannelOverwrite]>,
    ) -> Result<(), Failure>;

    /// How many changes to `guild`'s members may go now.
    fn room(&self, _guild: &str) -> Room {
        Room::Unknown
    }
    /// Where someone is in voice now.
    fn place(&self, _guild: &str, _user: &str) -> Place {
        Place::Unknown
    }
}

/// Whether a channel's rights `now` are neither those an undo `expects` to
/// find nor those it puts back: someone changed them since.
fn changed_since(
    now: &[ChannelOverwrite],
    back: &[ChannelOverwrite],
    expects: Option<&[ChannelOverwrite]>,
) -> bool {
    expects.is_some_and(|expects| !same_rights(now, expects) && !same_rights(now, back))
}

/// Where someone to move is, as Discord last said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// It hasn't said who is in voice, as while the connection is lost.
    Unknown,
    Nowhere,
    In(String),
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

    async fn rights(
        &self,
        guild: &str,
        channel: &str,
        rights: &[ChannelOverwrite],
        replace: bool,
        expects: Option<&[ChannelOverwrite]>,
    ) -> Result<(), Failure> {
        // As they are now, which may not be as when it was asked.
        let Some(now) = self.0.channel_rights(guild, channel) else {
            return Err(Failure::Refused("That channel is gone.".to_owned()));
        };
        let now: Vec<ChannelOverwrite> = now
            .into_iter()
            .map(|known| ChannelOverwrite {
                id: known.id,
                member: known.member,
                allow: known.allow,
                deny: known.deny,
            })
            .collect();
        let copied = copied_rights(&now, rights, replace);
        if changed_since(&now, &copied, expects) {
            return Err(Failure::Refused(
                "That channel's permissions were changed again since.".to_owned(),
            ));
        }
        // What an undo puts back goes all the same: Discord may not have
        // told yet of the change it undoes.
        if expects.is_none() && same_rights(&now, &copied) {
            return Ok(());
        }
        let copied = super::overwrites::overwrites(&copied);
        if !self.0.keeps_channel(guild, &copied) {
            return Err(Failure::Refused(
                "It would shut you out of that channel.".to_owned(),
            ));
        }
        self.0
            .stepping_up(|| self.0.sync_overwrites(channel, &copied))
            .await
            .map_err(|error| classify(&error))
    }

    fn room(&self, guild: &str) -> Room {
        self.0.members_room(guild)
    }

    fn place(&self, guild: &str, user: &str) -> Place {
        if !self.0.voice_known() {
            return Place::Unknown;
        }
        self.0
            .voice_place(guild, user)
            .map_or(Place::Nowhere, Place::In)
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
        PacedStep::Overwrites {
            room,
            rights,
            replace,
            expects,
        } => match discord::parse_room(room) {
            Some((guild, channel)) => {
                let expects = expects.as_deref();
                doer.rights(guild, channel, rights, *replace, expects).await
            }
            None => Err(Failure::Refused(NOT_DISCORD.to_owned())),
        },
    }
}

/// Someone to move in voice: their server and their id.
type Who = (String, String);

/// Whom a move moves, and to which voice channel, by its room id.
fn moved(step: &PacedStep) -> Option<(Who, &str)> {
    match step {
        PacedStep::Member {
            server,
            user,
            change: MemberChange::Move(Some(to)),
        } => Some(((server.clone(), user.clone()), to)),
        _ => None,
    }
}

/// The people a job still has to move, which more join while it goes on:
/// each once, to where they were sent last.
#[derive(Default)]
pub(super) struct Moves {
    waiting: Mutex<Waiting>,
    /// More people joined.
    joined: tokio::sync::Notify,
}

#[derive(Default)]
struct Waiting {
    order: VecDeque<Who>,
    steps: HashMap<Who, PacedStep>,
    /// How many people the job is of, those moved already too, and of how
    /// many groups.
    total: usize,
    groups: usize,
    /// The job ended: whoever comes now starts another.
    ended: bool,
}

impl Moves {
    fn new(steps: Vec<PacedStep>) -> Self {
        let moves = Self::default();
        // A new one takes any.
        let _ = moves.join(steps);
        moves
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Waiting> {
        self.waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Adds a group; someone waiting already goes where this one sends
    /// them, with one request. Gives it back once the job ended.
    fn join(&self, steps: Vec<PacedStep>) -> Result<(), Vec<PacedStep>> {
        let mut waiting = self.lock();
        if waiting.ended {
            return Err(steps);
        }
        waiting.groups += 1;
        for step in steps {
            let Some((who, _)) = moved(&step) else {
                continue;
            };
            if waiting.steps.insert(who.clone(), step).is_none() {
                waiting.order.push_back(who);
                waiting.total += 1;
            }
        }
        drop(waiting);
        self.joined.notify_one();
        Ok(())
    }

    /// Takes the first who `may` go.
    fn next(&self, mut may: impl FnMut(&Who) -> bool) -> Option<PacedStep> {
        let mut waiting = self.lock();
        let at = waiting.order.iter().position(&mut may)?;
        let who = waiting.order.remove(at)?;
        waiting.steps.remove(&who)
    }

    /// Someone whose request didn't go waits again, before the rest, unless
    /// they were sent elsewhere meanwhile.
    fn again(&self, step: PacedStep) {
        let Some((who, _)) = moved(&step) else {
            return;
        };
        let mut waiting = self.lock();
        if waiting.steps.contains_key(&who) {
            waiting.total = waiting.total.saturating_sub(1);
        } else {
            waiting.order.push_front(who.clone());
            waiting.steps.insert(who, step);
        }
    }

    /// Someone isn't in voice any more: the job is of one less.
    fn pass_over(&self) {
        let mut waiting = self.lock();
        waiting.total = waiting.total.saturating_sub(1);
    }

    fn total(&self) -> usize {
        self.lock().total
    }

    fn groups(&self) -> usize {
        self.lock().groups
    }

    /// Ends the job if nobody waits, or `anyway`; whether it ended.
    fn end(&self, anyway: bool) -> bool {
        let mut waiting = self.lock();
        waiting.ended |= anyway || waiting.order.is_empty();
        waiting.ended
    }
}

/// How often a job that waits looks whether it's still wanted.
const LOOK: Duration = Duration::from_millis(250);

/// Moves everyone of `moves`, and those who join them meanwhile: as many at
/// once as Discord's limits let go, the next as soon as one ends or the
/// limit refills. Where each is and goes is looked at as their turn comes:
/// who left voice is passed over, and who is there already needs no
/// request. A 429 holds everyone for as long as it asks, a lost connection
/// until it's back; neither counts as a failure. One Discord refuses keeps
/// its reason, and the rest are asked for all the same: a full channel takes
/// who is moved by someone with Move Members there.
async fn run_moves<D: Doer>(
    doer: &D,
    moves: &Moves,
    pace: Pace,
    stopped: &(dyn Fn() -> bool + Sync),
    went: &(dyn Fn(&PacedStep, bool, &Report) + Sync),
) -> Report {
    use futures_util::{FutureExt as _, StreamExt as _, stream::FuturesUnordered};
    let mut report = Report::default();
    // Until when nobody goes, and how often the connection failed in a row.
    let mut held = Instant::now();
    let mut lost = 0;
    // Those on their way; how often Discord failed at each, and when they
    // may go again; and where this job sent each last, which Discord may
    // not have told of yet.
    let mut away: HashSet<Who> = HashSet::new();
    // Those on their way since before Discord told of its limit, which its
    // first answer doesn't count.
    let mut blind: HashSet<Who> = HashSet::new();
    let mut tries: HashMap<Who, (u32, Instant)> = HashMap::new();
    let mut sent: HashMap<Who, String> = HashMap::new();
    let mut flying = FuturesUnordered::new();
    loop {
        report.stopped |= stopped();
        report.total = moves.total();
        let now = Instant::now();
        let mut until = now + LOOK;
        if held > now {
            until = until.min(held);
        } else if !report.stopped {
            // How many more of each server may go now.
            let mut free: HashMap<String, usize> = HashMap::new();
            let mut untold: HashSet<String> = HashSet::new();
            loop {
                let on_way = flying.len();
                let one = moves.next(|who| {
                    if away.contains(who) {
                        return false;
                    }
                    if let Some((_, at)) = tries.get(who)
                        && *at > now
                    {
                        until = until.min(*at);
                        return false;
                    }
                    if let Some(left) = free.get(&who.0) {
                        return *left > 0;
                    }
                    let guild = discord::parse_server(&who.0).unwrap_or_default();
                    let left = match doer.room(guild) {
                        Room::Unknown => {
                            untold.insert(who.0.clone());
                            pace.together.saturating_sub(on_way)
                        }
                        // Their answers say how many are left, once all came.
                        Room::Free(_) if blind.iter().any(|(server, _)| *server == who.0) => 0,
                        Room::Free(most) => most.min(MOST_TOGETHER.saturating_sub(on_way)),
                        // One goes, once those before the refill are
                        // answered, and nobody else until it is: however
                        // slow the answers, the limit is never passed.
                        Room::Refilled if away.iter().any(|(server, _)| *server == who.0) => 0,
                        Room::Refilled => {
                            untold.insert(who.0.clone());
                            MOST_TOGETHER.saturating_sub(on_way).min(1)
                        }
                        Room::Wait(wait) => {
                            until = until.min(now + wait);
                            0
                        }
                    };
                    free.insert(who.0.clone(), left);
                    left > 0
                });
                let Some(one) = one else {
                    break;
                };
                let Some((who, to)) = moved(&one) else {
                    continue;
                };
                let guild = discord::parse_server(&who.0).unwrap_or_default();
                let channel = discord::parse_room(to).map_or("", |(_, channel)| channel);
                match doer.place(guild, &who.1) {
                    Place::Nowhere => {
                        moves.pass_over();
                        report.total = moves.total();
                        continue;
                    }
                    Place::In(at)
                        if at == channel && sent.get(&who).is_none_or(|last| last == to) =>
                    {
                        report.done += 1;
                        went(&one, true, &report);
                        continue;
                    }
                    _ => {}
                }
                if let Some(left) = free.get_mut(&who.0) {
                    *left = left.saturating_sub(1);
                }
                if untold.contains(&who.0) {
                    blind.insert(who.clone());
                }
                away.insert(who);
                flying.push(async move {
                    let asked = async {
                        tokio::time::timeout(pace.patience, step(doer, &one))
                            .await
                            .unwrap_or_else(|_| {
                                Err(Failure::Lost("Discord didn't answer.".to_owned()))
                            })
                    };
                    let answer = backcord_discord::unsent::unless_stopped(asked, stopped).await;
                    (one, answer)
                });
            }
        }
        if flying.is_empty() && moves.end(report.stopped) {
            report.total = moves.total();
            return report;
        }
        let first = tokio::select! {
            Some(answered) = flying.next(), if !flying.is_empty() => answered,
            () = moves.joined.notified() => continue,
            () = tokio::time::sleep_until(until) => continue,
        };
        // All that came by now, before anyone else goes: a 429 among them
        // holds the rest.
        let mut answers = vec![first];
        while let Some(Some(answered)) = flying.next().now_or_never() {
            answers.push(answered);
        }
        report.total = moves.total();
        for (one, answer) in answers {
            let Some((who, to)) = moved(&one) else {
                continue;
            };
            away.remove(&who);
            blind.remove(&who);
            let now = Instant::now();
            let Some(answer) = answer else {
                report.stopped = true;
                continue;
            };
            if !matches!(answer, Err(Failure::Lost(_))) {
                lost = 0;
            }
            match answer {
                Ok(()) => {
                    tries.remove(&who);
                    sent.insert(who, to.to_owned());
                    report.done += 1;
                    went(&one, true, &report);
                }
                Err(Failure::Wait(wait) | Failure::Rest(wait, _)) => {
                    tracing::info!(?wait, "Discord limited a move; everyone waits it out");
                    held = held.max(now + wait.max(LEAST_WAIT));
                    moves.again(one);
                }
                Err(Failure::Lost(why)) => {
                    // Those on their way with it fail with it: once for them all.
                    if held <= now {
                        lost += 1;
                        held = now + pace.backoff * 2u32.pow(lost.min(TRANSIENT_TRIES) - 1);
                        tracing::info!(%why, lost, "a move didn't reach Discord; going again");
                    }
                    moves.again(one);
                }
                Err(Failure::Transient(why)) => {
                    let tried = tries.get(&who).map_or(1, |(tried, _)| tried + 1);
                    if tried <= TRANSIENT_TRIES {
                        tracing::info!(%why, tried, "a move failed for now; going again");
                        let at = now + pace.backoff * 2u32.pow(tried - 1);
                        tries.insert(who, (tried, at));
                        moves.again(one);
                    } else {
                        tries.remove(&who);
                        report.failures.push(why);
                        went(&one, false, &report);
                    }
                }
                Err(Failure::Gone(_)) => {
                    moves.pass_over();
                    report.total = moves.total();
                }
                Err(Failure::Refused(why)) => {
                    tracing::warn!(%why, step = ?one, "a move was refused");
                    report.failures.push(why);
                    went(&one, false, &report);
                }
            }
        }
    }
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
        return run_moves(doer, &Moves::new(steps), pace, stopped, went).await;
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

/// Tells how one change to a member went.
pub(super) fn tell_change(step: PacedStep, ok: bool, events: &UnboundedSender<Event>) {
    let (went, failed) = if ok {
        (vec![step], Vec::new())
    } else {
        (Vec::new(), vec![step])
    };
    let _ = events.send(Event::ChangesMade { went, failed });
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

/// What a job does: its steps, or people to move, whom more may join.
pub(super) enum Load {
    Steps(Vec<PacedStep>),
    Moves(std::sync::Arc<Moves>),
}

/// How fast a job goes, as measured: Discord lets a handful go at once and
/// then none for a while, so what counts is how many had gone, and for how
/// long, as the last such wait ended.
#[derive(Default)]
struct Speed {
    last: Duration,
    measured: Option<(Duration, usize)>,
}

/// A stretch with nothing done this long was a wait for Discord's limits.
const STRETCH: Duration = Duration::from_millis(700);
/// Before a first wait, how long a job goes until its speed is told.
const SOON: Duration = Duration::from_secs(5);

impl Speed {
    /// Another step ended `at` this long into the job, `before` it.
    fn step(&mut self, at: Duration, before: usize) {
        if before > 0 && at.saturating_sub(self.last) >= STRETCH {
            self.measured = Some((at, before));
        }
        self.last = at;
    }

    /// About how many seconds the `left` steps take, once `gone` went in
    /// `at`; none while it's too soon to tell.
    fn left(&self, at: Duration, gone: usize, left: usize) -> Option<u64> {
        let (took, of) = self
            .measured
            .or_else(|| (at >= SOON && gone > 0).then_some((at, gone)))?;
        if left == 0 {
            return None;
        }
        Some((took.as_secs_f64() / of as f64 * left as f64).ceil() as u64)
    }
}

/// Carries out a job, telling the core how far it is, once it has gone on
/// for `pace.quiet`, and how it went.
async fn job<D: Doer>(
    doer: &D,
    kind: PacedKind,
    load: Load,
    pace: Pace,
    stopped: &(dyn Fn() -> bool + Sync),
    done: &UnboundedSender<Done>,
    events: &UnboundedSender<Event>,
) {
    let total = AtomicUsize::new(match &load {
        Load::Steps(steps) => steps.len(),
        Load::Moves(moves) => moves.total(),
    });
    let began = Instant::now();
    let (gone, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let speed = Mutex::new(Speed::default());
    let progress = || {
        let (done, failed) = (gone.load(Ordering::SeqCst), failed.load(Ordering::SeqCst));
        let total = total.load(Ordering::SeqCst);
        let over = done + failed;
        let left = speed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .left(began.elapsed(), over, total.saturating_sub(over));
        let _ = events.send(Event::PacedProgress {
            kind,
            done,
            failed,
            total,
            left,
        });
    };
    // The changes to members and channels made, and those refused.
    let changes = Mutex::new((Vec::new(), Vec::new()));
    let went = |step: &PacedStep, ok: bool, report: &Report| {
        if matches!(
            step,
            PacedStep::Member { .. } | PacedStep::Overwrites { .. }
        ) {
            let mut changes = changes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if ok {
                changes.0.push(step.clone());
            } else {
                changes.1.push(step.clone());
            }
        }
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
        let before = gone.load(Ordering::SeqCst) + failed.load(Ordering::SeqCst);
        speed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .step(began.elapsed(), before);
        gone.store(report.done, Ordering::SeqCst);
        failed.store(report.failures.len(), Ordering::SeqCst);
        total.store(report.total, Ordering::SeqCst);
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
    let going = async {
        match load {
            Load::Steps(steps) => (run(doer, steps, pace, now_ms, stopped, &went).await, 1),
            Load::Moves(moves) => {
                let report = run_moves(doer, &moves, pace, stopped, &went).await;
                (report, moves.groups())
            }
        }
    };
    let (report, jobs) = tokio::select! {
        ended = going => ended,
        report = late => (report, 1),
    };
    tracing::info!(
        ?kind,
        done = report.done,
        total = report.total,
        failed = report.failures.len(),
        stopped = report.stopped,
        "a paced bulk action ended"
    );
    let (went, failed) = changes
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !went.is_empty() || !failed.is_empty() {
        let _ = events.send(Event::ChangesMade { went, failed });
    }
    let _ = events.send(Event::PacedDone {
        kind,
        done: report.done,
        total: report.total,
        failures: report.failures,
        stopped: report.stopped,
        jobs,
    });
}

/// The people being moved now, and the epoch of their job: the next group
/// joins them.
static MOVING: Mutex<Option<(u64, std::sync::Arc<Moves>)>> = Mutex::new(None);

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
                jobs: 1,
            });
            return;
        }
    };
    let raised = &EPOCHS[lane(kind)];
    let epoch = raised.load(Ordering::SeqCst);
    let load = if kind == PacedKind::Move {
        let mut moving = MOVING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let steps = match moving.as_ref().filter(|(of, _)| *of == epoch) {
            Some((_, moves)) => match moves.join(steps) {
                Ok(()) => return,
                Err(steps) => steps,
            },
            None => steps,
        };
        let moves = std::sync::Arc::new(Moves::new(steps));
        *moving = Some((epoch, moves.clone()));
        Load::Moves(moves)
    } else {
        Load::Steps(steps)
    };
    let (done, events) = (done.clone(), events.clone());
    tokio::spawn(async move {
        let _turn = turn(kind).lock().await;
        let stopped = || raised.load(Ordering::SeqCst) != epoch || events.is_closed();
        job(
            &Live(discord),
            kind,
            load,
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
