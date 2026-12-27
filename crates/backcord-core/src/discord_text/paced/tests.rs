//! Paced bulk actions against a stand-in for Discord that answers some
//! requests with 429s, 500s and network failures before taking them.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use backcord_discord::limits::Limits;
use reqwest::header::HeaderMap;

use super::*;

/// How the stand-in answers a request before it takes it.
#[derive(Clone, Copy, Debug)]
enum Trouble {
    /// A 429 asking to wait this many milliseconds.
    TooMany(u64),
    /// A 500.
    Broken,
    /// No answer.
    Unreachable,
    /// A refusal for good.
    Forbidden,
}

impl Trouble {
    fn failure(self) -> Failure {
        match self {
            Self::TooMany(ms) => Failure::Wait(Duration::from_millis(ms)),
            Self::Broken => Failure::Transient("Discord answered 500".into()),
            Self::Unreachable => Failure::Lost("Can't reach Discord.".into()),
            Self::Forbidden => Failure::Refused("Missing Permissions".into()),
        }
    }
}

/// Discord as the tests see it: what it took, and the troubles each
/// request meets first, in order, by message id, member or channel.
#[derive(Default)]
struct Fake {
    bot: bool,
    troubles: Mutex<HashMap<String, VecDeque<Trouble>>>,
    deleted: Mutex<Vec<String>>,
    moved: Mutex<Vec<(String, MemberChange)>>,
    muted: Mutex<Vec<String>>,
    /// The channels given rights, and with how many roles and members.
    given: Mutex<Vec<(String, usize)>>,
    bulk_calls: AtomicUsize,
    requests: AtomicUsize,
    /// How long it takes to answer a change to a member, how many it was
    /// asked at once at the most, and when each came.
    latency: Duration,
    /// Its requests are on their way as they come, rather than waiting for
    /// Discord's limits.
    sends: bool,
    flying: AtomicUsize,
    most: AtomicUsize,
    asked: Mutex<Vec<tokio::time::Instant>>,
    /// When it last answered a member's change with a 429.
    limited: Mutex<Option<tokio::time::Instant>>,
    /// The limit on its members' changes, if it tells of one.
    bucket: Option<Mutex<Bucket>>,
    /// Who is in which voice channel, if it said.
    voice: Option<HashMap<String, String>>,
    /// How many more people the channel they go to takes.
    takes: Option<usize>,
    /// BACKCORD's own limits on the way to it, as the app keeps them; they
    /// learn `bucket` from its answers' headers.
    limits: Option<Limits>,
}

/// So many changes in each stretch of time, as Discord's bucket headers
/// say; one beyond is refused.
struct Bucket {
    limit: usize,
    window: Duration,
    taken: usize,
    /// When it refills, from the first change it took.
    reset: Option<tokio::time::Instant>,
    refused: usize,
}

impl Bucket {
    fn of(limit: usize, window: Duration) -> Mutex<Self> {
        Mutex::new(Self {
            limit,
            window,
            taken: 0,
            reset: None,
            refused: 0,
        })
    }

    /// Takes a change, or says how long to wait.
    fn take(&mut self) -> Result<(), Failure> {
        let now = tokio::time::Instant::now();
        let reset = match self.reset {
            Some(reset) if reset > now => reset,
            _ => {
                self.taken = 0;
                now + self.window
            }
        };
        self.reset = Some(reset);
        if self.taken >= self.limit {
            self.refused += 1;
            return Err(Failure::Wait(reset - now));
        }
        self.taken += 1;
        Ok(())
    }

    fn room(&self) -> Room {
        let now = tokio::time::Instant::now();
        match self.reset {
            None => Room::Unknown,
            Some(reset) if reset <= now => Room::Refilled,
            Some(reset) if self.taken >= self.limit => Room::Wait(reset - now),
            Some(_) => Room::Free(self.limit - self.taken),
        }
    }

    /// The headers of an answer to a change it took now.
    fn headers(&self) -> HeaderMap {
        let left = self.reset.map_or(Duration::ZERO, |reset| {
            reset.saturating_duration_since(tokio::time::Instant::now())
        });
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-ratelimit-bucket", "members".to_owned()),
            (
                "x-ratelimit-remaining",
                (self.limit - self.taken).to_string(),
            ),
            (
                "x-ratelimit-reset-after",
                format!("{:.3}", left.as_secs_f64()),
            ),
        ] {
            headers.insert(name, value.parse().unwrap());
        }
        headers
    }
}

/// The route of a change to a member, as BACKCORD's limits know it.
const ROUTE: &str = "PATCH /guilds/10/members/:id";

impl Fake {
    fn trouble(&self, key: &str, troubles: &[Trouble]) {
        self.troubles
            .lock()
            .unwrap()
            .entry(key.to_owned())
            .or_default()
            .extend(troubles);
    }

    /// The next trouble for `key`, as a failure, if any is left.
    fn next(&self, key: &str) -> Result<(), Failure> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        match self
            .troubles
            .lock()
            .unwrap()
            .get_mut(key)
            .and_then(VecDeque::pop_front)
        {
            Some(trouble) => Err(trouble.failure()),
            None => Ok(()),
        }
    }
}

impl Doer for Fake {
    fn bulk(&self) -> bool {
        self.bot
    }

    async fn delete(&self, _channel: &str, id: &str, _scrub: bool) -> Result<(), Failure> {
        self.next(id)?;
        self.deleted.lock().unwrap().push(id.to_owned());
        Ok(())
    }

    async fn bulk_delete(&self, channel: &str, ids: &[String]) -> Result<(), Failure> {
        assert!(
            (2..=BULK_MOST).contains(&ids.len()),
            "{} at once",
            ids.len()
        );
        self.bulk_calls.fetch_add(1, Ordering::SeqCst);
        self.next(&format!("bulk:{channel}"))?;
        self.deleted.lock().unwrap().extend(ids.iter().cloned());
        Ok(())
    }

    async fn member(&self, guild: &str, user: &str, change: MemberChange) -> Result<(), Failure> {
        assert_eq!(guild, "10");
        if let Some(limits) = &self.limits {
            limits
                .acquire(ROUTE)
                .await
                .expect("no wait of over a minute");
        }
        self.asked.lock().unwrap().push(tokio::time::Instant::now());
        let flying = self.flying.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(flying, Ordering::SeqCst);
        if self.sends {
            backcord_discord::unsent::going();
        }
        let (allowed, headers) = match &self.bucket {
            Some(bucket) => {
                let mut bucket = bucket.lock().unwrap();
                (bucket.take(), bucket.headers())
            }
            None => (Ok(()), HeaderMap::new()),
        };
        if !self.latency.is_zero() {
            tokio::time::sleep(self.latency).await;
        }
        self.flying.fetch_sub(1, Ordering::SeqCst);
        if let Some(limits) = &self.limits {
            limits.update(ROUTE, &headers);
        }
        let answer = allowed.and(self.next(user));
        if matches!(answer, Err(Failure::Wait(_))) {
            *self.limited.lock().unwrap() = Some(tokio::time::Instant::now());
        }
        answer?;
        if self
            .takes
            .is_some_and(|takes| self.moved.lock().unwrap().len() >= takes)
        {
            return Err(Failure::Refused("Unknown error".into()));
        }
        self.moved.lock().unwrap().push((user.to_owned(), change));
        Ok(())
    }

    async fn notify(&self, guild: &str, _change: NotificationChange) -> Result<(), Failure> {
        self.next(guild)?;
        self.muted.lock().unwrap().push(guild.to_owned());
        Ok(())
    }

    async fn rights(
        &self,
        _guild: &str,
        channel: &str,
        rights: &[ChannelOverwrite],
        _replace: bool,
        _expects: Option<&[ChannelOverwrite]>,
    ) -> Result<(), Failure> {
        self.next(channel)?;
        let given = (channel.to_owned(), rights.len());
        self.given.lock().unwrap().push(given);
        Ok(())
    }

    fn room(&self, _guild: &str) -> Room {
        if let Some(limits) = &self.limits {
            return limits.room(ROUTE);
        }
        match &self.bucket {
            Some(bucket) => bucket.lock().unwrap().room(),
            None => Room::Unknown,
        }
    }

    fn place(&self, _guild: &str, user: &str) -> Place {
        match &self.voice {
            Some(voice) => voice.get(user).cloned().map_or(Place::Nowhere, Place::In),
            None => Place::Unknown,
        }
    }
}

/// No pause between steps, and a millisecond's after a failure, so the
/// tests take no time.
const QUICK: Pace = Pace {
    gap: Duration::ZERO,
    jitter: Duration::ZERO,
    backoff: Duration::from_millis(1),
    together: 1,
    quiet: Duration::ZERO,
    waits: None,
    patience: PATIENCE,
};

/// As [`QUICK`], four at once, as people are moved.
const TOGETHER: Pace = Pace {
    together: 4,
    ..QUICK
};

/// The moves of this many people, "0" and on, to Den.
fn moves(count: usize) -> Vec<PacedStep> {
    (0..count)
        .map(|user| PacedStep::Member {
            server: "discord:10".into(),
            user: user.to_string(),
            change: MemberChange::Move(Some("discord:10:13".into())),
        })
        .collect()
}

/// A message id sent `ms` after Discord's epoch.
fn id_at(ms: u64, index: u64) -> String {
    ((ms << 22) | index).to_string()
}

/// The time it is in the tests: a day after the messages were sent.
fn now() -> u64 {
    backcord_discord::message::snowflake_ms(&id_at(10_000_000_000, 0)) + 24 * 3600 * 1000
}

fn deletions(count: u64) -> Vec<PacedStep> {
    (0..count)
        .map(|index| PacedStep::Delete {
            room: "discord:10:11".into(),
            item: format!("d:{}", id_at(10_000_000_000, index)),
            scrub: false,
        })
        .collect()
}

fn ids(steps: &[PacedStep]) -> Vec<String> {
    steps
        .iter()
        .filter_map(deletion)
        .map(|(_, _, id)| id.to_owned())
        .collect()
}

async fn run_quick(fake: &Fake, steps: Vec<PacedStep>) -> (Report, usize) {
    run_at(fake, steps, QUICK).await
}

async fn run_at(fake: &Fake, steps: Vec<PacedStep>, pace: Pace) -> (Report, usize) {
    let heard = AtomicUsize::new(0);
    let report = run(fake, steps, pace, now(), &|| false, &|_, _, _| {
        heard.fetch_add(1, Ordering::SeqCst);
    })
    .await;
    (report, heard.into_inner())
}

#[tokio::test]
async fn deletes_all_250_picked_messages_through_429s_a_500_and_a_lost_connection() {
    let fake = Fake::default();
    let steps = deletions(250);
    let wanted = ids(&steps);
    for (index, id) in wanted.iter().enumerate() {
        if index % 10 == 3 {
            fake.trouble(id, &[Trouble::TooMany(2), Trouble::TooMany(1)]);
        }
    }
    fake.trouble(&wanted[7], &[Trouble::Broken]);
    fake.trouble(&wanted[123], &[Trouble::Unreachable, Trouble::Broken]);
    let (report, heard) = run_quick(&fake, steps).await;
    assert_eq!(
        report,
        Report {
            done: 250,
            total: 250,
            failures: Vec::new(),
            stopped: false
        }
    );
    assert_eq!(heard, 250, "each step tells how it went");
    let mut deleted = fake.deleted.into_inner().unwrap();
    deleted.sort();
    let mut wanted = wanted;
    wanted.sort();
    assert_eq!(deleted, wanted, "every one deleted, once");
}

#[tokio::test]
async fn a_bot_deletes_a_hundred_at_a_time_and_old_messages_one_by_one() {
    let fake = Fake {
        bot: true,
        ..Fake::default()
    };
    let mut steps = deletions(250);
    // Older than two weeks: Discord's bulk delete won't take it.
    steps.push(PacedStep::Delete {
        room: "discord:10:11".into(),
        item: format!("d:{}", id_at(10_000_000_000 - 20 * 24 * 3600 * 1000, 0)),
        scrub: false,
    });
    // A DM's: never in bulk.
    steps.push(PacedStep::Delete {
        room: "discord:@me:12".into(),
        item: format!("d:{}", id_at(10_000_000_000, 999)),
        scrub: false,
    });
    fake.trouble(
        "bulk:11",
        &[Trouble::TooMany(2), Trouble::Broken, Trouble::TooMany(1)],
    );
    let wanted = ids(&steps);
    let (report, _) = run_quick(&fake, steps).await;
    assert_eq!((report.done, report.total), (252, 252));
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(
        fake.bulk_calls.load(Ordering::SeqCst),
        3 + 3,
        "3 batches, 3 sent again"
    );
    let mut deleted = fake.deleted.into_inner().unwrap();
    deleted.sort();
    let mut wanted = wanted;
    wanted.sort();
    assert_eq!(deleted, wanted);
}

#[tokio::test]
async fn a_bulk_delete_refused_goes_one_at_a_time() {
    let fake = Fake {
        bot: true,
        ..Fake::default()
    };
    fake.trouble("bulk:11", &[Trouble::Forbidden]);
    let steps = deletions(40);
    let wanted = ids(&steps);
    let (report, heard) = run_quick(&fake, steps).await;
    assert_eq!((report.done, heard), (40, 40));
    assert_eq!(fake.deleted.into_inner().unwrap(), wanted, "in order");
}

#[tokio::test]
async fn moves_everyone_picked_through_429s_and_a_500() {
    let fake = Fake::default();
    for user in (0..60).step_by(7) {
        fake.trouble(&user.to_string(), &[Trouble::TooMany(1)]);
    }
    fake.trouble("30", &[Trouble::Broken, Trouble::Unreachable]);
    let (report, heard) = run_at(&fake, moves(60), TOGETHER).await;
    assert_eq!((report.done, report.total, heard), (60, 60, 60));
    assert!(report.failures.is_empty());
    let moved = fake.moved.into_inner().unwrap();
    let users: std::collections::HashSet<&str> =
        moved.iter().map(|(user, _)| user.as_str()).collect();
    assert_eq!((moved.len(), users.len()), (60, 60), "each once");
    assert!(
        moved
            .iter()
            .all(|(_, change)| *change == MemberChange::Move(Some("discord:10:13".into())))
    );
}

/// People go four at once, no more, and one refused doesn't stop the rest.
#[tokio::test]
async fn people_moved_go_four_at_once() {
    let fake = Fake {
        latency: Duration::from_millis(10),
        ..Fake::default()
    };
    fake.trouble("2", &[Trouble::Forbidden]);
    let (report, heard) = run_at(&fake, moves(10), TOGETHER).await;
    assert_eq!((report.done, heard), (9, 10));
    assert_eq!(report.failures, ["Missing Permissions"]);
    assert_eq!(fake.most.load(Ordering::SeqCst), 4);
    // The others stay one at a time.
    let fake = Fake {
        latency: Duration::from_millis(1),
        ..Fake::default()
    };
    run_quick(&fake, moves(5)).await;
    assert_eq!(fake.most.load(Ordering::SeqCst), 1);
}

/// A 429 holds everyone not asked for yet, for as long as it says, and then
/// all go.
#[tokio::test]
async fn a_429_holds_the_moves_after_it_and_loses_none() {
    let fake = Fake {
        latency: Duration::from_millis(5),
        ..Fake::default()
    };
    fake.trouble("1", &[Trouble::TooMany(150)]);
    let (report, _) = run_at(&fake, moves(12), TOGETHER).await;
    assert_eq!((report.done, report.failures.len()), (12, 0));
    let limited = fake.limited.into_inner().unwrap().expect("a 429");
    let after: Vec<Duration> = fake
        .asked
        .into_inner()
        .unwrap()
        .into_iter()
        .filter(|asked| *asked > limited)
        .map(|asked| asked - limited)
        .collect();
    assert!(!after.is_empty());
    assert!(
        after.iter().all(|wait| *wait >= Duration::from_millis(140)),
        "{after:?}"
    );
}

/// Once Discord tells of its limit, as many go at once as it lets, and the
/// next as soon as it refills: 60 people take the time of 60 people's
/// limit, and none is ever asked for beyond it.
#[tokio::test]
async fn a_crowd_moves_as_fast_as_the_limit_lets() {
    let window = Duration::from_millis(200);
    let fake = Fake {
        latency: Duration::from_millis(5),
        bucket: Some(Bucket::of(10, window)),
        ..Fake::default()
    };
    let began = std::time::Instant::now();
    let (report, heard) = run_at(&fake, moves(60), TOGETHER).await;
    let took = began.elapsed();
    assert_eq!((report.done, report.total, heard), (60, 60, 60));
    assert!(report.failures.is_empty());
    assert_eq!(fake.bucket.unwrap().into_inner().unwrap().refused, 0);
    // One goes to learn each refill, and then all the rest it lets.
    assert_eq!(fake.most.load(Ordering::SeqCst), 9, "all it lets, at once");
    // Six windows' worth: five waits between them.
    assert!(took >= window * 5, "{took:?}");
    assert!(took < window * 9, "no idling between: {took:?}");
}

/// Through the limits the app keeps, with answers slower than they wait for
/// the first after a refill: one goes then, and nobody else until it's
/// answered, so Discord never gets one more than it lets.
#[tokio::test]
async fn slow_answers_never_let_one_too_many_go() {
    let fake = Fake {
        latency: Duration::from_millis(400),
        bucket: Some(Bucket::of(10, Duration::from_secs(1))),
        limits: Some(Limits::default()),
        ..Fake::default()
    };
    let (report, heard) = run_at(&fake, moves(30), TOGETHER).await;
    assert_eq!((report.done, report.total, heard), (30, 30, 30));
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(fake.bucket.unwrap().into_inner().unwrap().refused, 0);
    assert_eq!(fake.most.load(Ordering::SeqCst), 9);
}

/// However roomy the limit is, no more than [`MOST_TOGETHER`] at once.
#[tokio::test]
async fn a_roomy_limit_still_keeps_to_the_most_at_once() {
    let fake = Fake {
        latency: Duration::from_millis(5),
        bucket: Some(Bucket::of(1000, Duration::from_secs(5))),
        ..Fake::default()
    };
    let (report, _) = run_at(&fake, moves(100), TOGETHER).await;
    assert_eq!(report.done, 100);
    assert_eq!(fake.most.load(Ordering::SeqCst), MOST_TOGETHER);
}

/// Nobody runs out of tries by waiting, however often Discord asks to.
#[tokio::test]
async fn five_hundred_go_through_429_after_429() {
    let fake = Fake::default();
    fake.trouble("0", &[Trouble::TooMany(0); 20]);
    for user in (50..500).step_by(50) {
        fake.trouble(&user.to_string(), &[Trouble::TooMany(2)]);
    }
    let (report, heard) = run_at(&fake, moves(500), TOGETHER).await;
    assert_eq!((report.done, report.total, heard), (500, 500, 500));
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let moved = fake.moved.into_inner().unwrap();
    let users: HashSet<&str> = moved.iter().map(|(user, _)| user.as_str()).collect();
    assert_eq!((moved.len(), users.len()), (500, 500), "each once");
}

/// Who left voice meanwhile is passed over and who is there already is
/// done, with no request for either.
#[tokio::test]
async fn who_left_or_is_there_already_takes_no_request() {
    let at = |user: &str, channel: &str| (user.to_owned(), channel.to_owned());
    let fake = Fake {
        voice: Some([at("0", "12"), at("1", "13"), at("3", "12")].into()),
        ..Fake::default()
    };
    let (report, _) = run_at(&fake, moves(4), TOGETHER).await;
    assert_eq!((report.done, report.total), (3, 3), "one left voice");
    assert!(report.failures.is_empty());
    assert_eq!(fake.requests.load(Ordering::SeqCst), 2);
}

/// A channel that takes no more people says so with a code nobody knows for
/// sure, and a full one takes who is moved by someone with Move Members
/// there: each refusal keeps Discord's reason, and all are asked for.
#[tokio::test]
async fn a_refusal_keeps_its_reason_and_the_rest_are_asked_for() {
    let fake = Fake {
        takes: Some(3),
        ..Fake::default()
    };
    let (report, heard) = run_at(&fake, moves(40), TOGETHER).await;
    assert_eq!((report.done, report.total, heard), (3, 40, 40));
    assert_eq!(report.failures.len(), 37);
    assert!(report.failures.iter().all(|why| why == "Unknown error"));
    assert_eq!(fake.requests.load(Ordering::SeqCst), 40, "each asked once");
}

/// A connection lost for longer than any failure's tries only makes them
/// wait.
#[tokio::test]
async fn moves_go_on_once_the_connection_is_back() {
    let fake = Fake::default();
    for user in 0..4 {
        fake.trouble(&user.to_string(), &[Trouble::Unreachable; 9]);
    }
    let (report, _) = run_at(&fake, moves(12), TOGETHER).await;
    assert_eq!((report.done, report.total), (12, 12));
    assert!(report.failures.is_empty(), "{:?}", report.failures);
}

/// A group moved while another is joins its job: someone still waiting goes
/// once, to where they were sent last.
#[tokio::test]
async fn a_group_moved_meanwhile_joins_the_job() {
    const VAULT: &str = "discord:10:14";
    let fake = Fake {
        latency: Duration::from_millis(30),
        ..Fake::default()
    };
    let to_vault = |user: &str| PacedStep::Member {
        server: "discord:10".into(),
        user: user.into(),
        change: MemberChange::Move(Some(VAULT.into())),
    };
    let queue = Moves::new(moves(10));
    let (report, ()) = tokio::join!(
        run_moves(&fake, &queue, TOGETHER, &|| false, &|_, _, _| {}),
        async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            // One on their way, one waiting, one new.
            assert!(queue.join(["0", "9", "20"].map(to_vault).into()).is_ok());
        }
    );
    assert_eq!((report.done, report.total), (12, 12));
    assert_eq!(queue.groups(), 2);
    let moved = fake.moved.into_inner().unwrap();
    let went = |user: &str| -> Vec<&str> {
        moved
            .iter()
            .filter(|(who, _)| who == user)
            .filter_map(|(_, change)| match change {
                MemberChange::Move(to) => to.as_deref(),
                _ => None,
            })
            .collect()
    };
    assert_eq!(went("9"), [VAULT], "once, to the last");
    assert_eq!(went("20"), [VAULT]);
    assert_eq!(went("0").last(), Some(&VAULT));
    // Ended, it takes nobody: they start another.
    assert!(queue.join(moves(1)).is_err());
}

/// How long is left comes from the pace the limit's waits set, not from how
/// fast the first few went.
#[test]
fn the_time_left_follows_the_limits_pace() {
    let ms = Duration::from_millis;
    let mut speed = Speed::default();
    for gone in 0..10 {
        speed.step(ms(100 + gone * 10), gone as usize);
    }
    assert_eq!(speed.left(ms(200), 10, 200), None, "too soon to tell");
    speed.step(ms(10_000), 10);
    assert_eq!(speed.left(ms(10_050), 12, 200), Some(200));
    assert_eq!(speed.left(ms(10_050), 12, 0), None);
    // With no waits, as fast as it went so far.
    assert_eq!(Speed::default().left(ms(6000), 3, 30), Some(60));
}

/// Stop ends the moves too: those on their way end, and no more go.
#[tokio::test]
async fn stop_ends_the_moves() {
    let fake = Fake::default();
    let report = run(
        &fake,
        moves(50),
        TOGETHER,
        now(),
        &|| fake.requests.load(Ordering::SeqCst) >= 10,
        &|_, _, _| {},
    )
    .await;
    assert!(report.stopped);
    assert!((10..=13).contains(&report.done), "{}", report.done);
}

/// Stopped while Discord's limits hold them, the moves asked for never go,
/// at once rather than after the wait; those on their way keep their
/// outcome.
#[tokio::test]
async fn stop_ends_moves_held_by_the_limits_and_keeps_those_sent() {
    let stopped_at_four = |fake: &Fake| fake.asked.lock().unwrap().len() >= 4;
    let held = Fake {
        latency: Duration::from_secs(60),
        ..Fake::default()
    };
    let report = tokio::time::timeout(
        Duration::from_secs(20),
        run(
            &held,
            moves(8),
            TOGETHER,
            now(),
            &|| stopped_at_four(&held),
            &|_, _, _| {},
        ),
    )
    .await
    .expect("it ends without the wait");
    assert!(report.stopped);
    assert_eq!(report.done, 0);
    assert!(held.moved.lock().unwrap().is_empty());
    let sent = Fake {
        latency: Duration::from_millis(700),
        sends: true,
        ..Fake::default()
    };
    let report = run(
        &sent,
        moves(8),
        TOGETHER,
        now(),
        &|| stopped_at_four(&sent),
        &|_, _, _| {},
    )
    .await;
    assert!(report.stopped);
    assert_eq!((report.done, sent.moved.lock().unwrap().len()), (4, 4));
}

/// One request never answered doesn't keep Stop from ending the moves.
#[tokio::test]
async fn stop_ends_moves_never_answered() {
    let fake = Fake {
        latency: Duration::from_secs(3600),
        sends: true,
        ..Fake::default()
    };
    let pace = Pace {
        patience: Duration::from_millis(300),
        ..TOGETHER
    };
    let report = tokio::time::timeout(
        Duration::from_secs(20),
        run(
            &fake,
            moves(8),
            pace,
            now(),
            &|| fake.asked.lock().unwrap().len() >= 4,
            &|_, _, _| {},
        ),
    )
    .await
    .expect("it ends without the answers");
    assert!(report.stopped);
    assert_eq!(report.done, 0);
    // Far sooner than any other request gives up, though later than a slow
    // answer.
    let patience = Pace::of(PacedKind::Move).patience;
    assert!((Duration::from_secs(5)..=Duration::from_secs(30)).contains(&patience));
}

/// While BACKCORD itself asks nothing, a job with a Stop waits, and a forward,
/// which has none, says so at once.
#[tokio::test]
async fn a_forward_tells_of_the_rest_at_once_and_a_job_waits_it_out() {
    use backcord_discord::api::Resting;
    let resting = |wait| classify(&anyhow::Error::new(Resting(wait)));
    let long = Duration::from_secs(600);
    let asked = AtomicUsize::new(0);
    let told = tokio::time::timeout(
        Duration::from_secs(20),
        attempt(&Pace::FORWARD, &|| false, || async {
            asked.fetch_add(1, Ordering::SeqCst);
            Err(resting(long))
        }),
    )
    .await
    .expect("told without the wait");
    assert_eq!(told, Err(Some(Resting(long).to_string())));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    let waited = attempt(&QUICK, &|| false, || async {
        match asked.fetch_add(1, Ordering::SeqCst) {
            1..=3 => Err(resting(Duration::from_millis(1))),
            _ => Ok(()),
        }
    })
    .await;
    assert_eq!(waited, Ok(()));
    assert_eq!(asked.load(Ordering::SeqCst), 5);
}

/// People moved don't wait for the deletions going on, and Stop on one
/// leaves the other going.
#[test]
fn moves_have_a_turn_and_a_stop_of_their_own() {
    let deleting = turn(PacedKind::Delete).blocking_lock();
    drop(turn(PacedKind::Move).blocking_lock());
    drop(deleting);
    let raised = |kind| EPOCHS[lane(kind)].load(Ordering::SeqCst);
    let (deletions, moves) = (raised(PacedKind::Delete), raised(PacedKind::Move));
    stop(PacedKind::Move);
    assert!(raised(PacedKind::Move) > moves);
    assert_eq!(raised(PacedKind::Delete), deletions);
    assert_eq!(lane(PacedKind::Members), lane(PacedKind::Delete));
}

/// What a job of two moves tells the core, each answered after `latency`,
/// with 40 ms before it says how far it is.
async fn told(latency: Duration) -> Vec<Event> {
    let fake = Fake {
        latency,
        ..Fake::default()
    };
    let (done, _deleted) = tokio::sync::mpsc::unbounded_channel();
    let (events, mut heard) = tokio::sync::mpsc::unbounded_channel();
    let pace = Pace {
        quiet: Duration::from_millis(40),
        ..TOGETHER
    };
    let steps = moves(2);
    job(
        &fake,
        PacedKind::Move,
        Load::Steps(steps),
        pace,
        &|| false,
        &done,
        &events,
    )
    .await;
    drop(events);
    let mut told = Vec::new();
    while let Some(event) = heard.recv().await {
        told.push(event);
    }
    told
}

/// People moved in a moment never say how far they are, so no banner
/// flashes; a job that takes longer says it though nothing ended yet.
#[tokio::test]
async fn a_short_job_says_only_that_it_ended() {
    let short = told(Duration::ZERO).await;
    assert!(matches!(
        short.as_slice(),
        [
            Event::ChangesMade { went, failed },
            Event::PacedDone {
                done: 2,
                total: 2,
                ..
            }
        ] if went.len() == 2 && failed.is_empty()
    ));
    let long = told(Duration::from_millis(200)).await;
    assert!(matches!(
        long.first(),
        Some(Event::PacedProgress {
            done: 0,
            failed: 0,
            total: 2,
            ..
        })
    ));
    assert!(matches!(
        long.last(),
        Some(Event::PacedDone { done: 2, .. })
    ));
}

#[tokio::test]
async fn mutes_every_server_through_429s() {
    let fake = Fake::default();
    let steps: Vec<PacedStep> = (10..60)
        .map(|guild| PacedStep::Notify {
            server: format!("discord:{guild}"),
            change: NotificationChange::Mute(crate::chat::Muting::Always),
        })
        .collect();
    fake.trouble("20", &[Trouble::TooMany(1), Trouble::Broken]);
    let (report, heard) = run_quick(&fake, steps).await;
    assert_eq!((report.done, report.total, heard), (50, 50, 50));
    let wanted: Vec<String> = (10..60).map(|guild: u32| guild.to_string()).collect();
    assert_eq!(fake.muted.into_inner().unwrap(), wanted, "each once");
}

/// The same rights for this many channels, "20" and on.
fn rights(count: u64) -> Vec<PacedStep> {
    (20..20 + count)
        .map(|channel| PacedStep::Overwrites {
            room: format!("discord:10:{channel}"),
            rights: vec![ChannelOverwrite::default(); 2],
            replace: true,
            expects: None,
        })
        .collect()
}

#[test]
fn an_undo_that_waited_leaves_a_newer_change() {
    let rights = |allow| {
        vec![ChannelOverwrite {
            id: "20".into(),
            allow,
            ..ChannelOverwrite::default()
        }]
    };
    let (old, set, newer) = (rights(1), rights(2), rights(4));
    assert!(!changed_since(&set, &old, Some(&set)));
    assert!(!changed_since(&old, &old, Some(&set)), "not told of yet");
    assert!(changed_since(&newer, &old, Some(&set)));
    assert!(!changed_since(&newer, &old, None), "a copy goes over any");
}

#[tokio::test]
async fn rights_go_to_each_channel_once_and_stop_halfway() {
    let fake = Fake::default();
    fake.trouble("21", &[Trouble::TooMany(1), Trouble::Broken]);
    fake.trouble("22", &[Trouble::Forbidden]);
    let (report, heard) = run_quick(&fake, rights(4)).await;
    assert_eq!((report.done, report.total, heard), (3, 4, 4));
    assert_eq!(report.failures, ["Missing Permissions"]);
    let wanted = ["20", "21", "23"].map(|channel| (channel.to_owned(), 2));
    assert_eq!(fake.given.into_inner().unwrap(), wanted);

    let fake = Fake::default();
    let halfway = || fake.requests.load(Ordering::SeqCst) >= 2;
    let report = run(&fake, rights(4), QUICK, now(), &halfway, &|_, _, _| {}).await;
    assert!(report.stopped);
    assert_eq!((report.done, report.total), (2, 4));
}

#[tokio::test]
async fn a_refused_step_says_why_and_the_rest_go_on() {
    let fake = Fake::default();
    let steps = deletions(5);
    let wanted = ids(&steps);
    fake.trouble(&wanted[1], &[Trouble::Forbidden]);
    // A failure of Discord's own that lasts: going again gives up at last.
    fake.trouble(&wanted[3], &[Trouble::Broken; 10]);
    let (report, heard) = run_quick(&fake, steps).await;
    assert_eq!((report.done, report.total, heard), (3, 5, 5));
    assert_eq!(
        report.failures,
        ["Missing Permissions", "Discord answered 500"]
    );
}

#[tokio::test]
async fn stop_ends_the_job_with_what_it_did() {
    let fake = Fake::default();
    let steps = deletions(50);
    let report = run(
        &fake,
        steps,
        QUICK,
        now(),
        &|| fake.requests.load(Ordering::SeqCst) >= 10,
        &|_, _, _| {},
    )
    .await;
    assert!(report.stopped);
    assert_eq!((report.done, report.total), (10, 50));
}

#[test]
fn a_429_waits_what_discord_asks_and_a_500_goes_again() {
    use backcord_discord::api::{Refused, SlowDown};
    use reqwest::StatusCode;
    let limited = anyhow::Error::new(Refused(StatusCode::TOO_MANY_REQUESTS))
        .context(SlowDown(Duration::from_secs(3)));
    assert!(matches!(classify(&limited), Failure::Wait(wait) if wait == Duration::from_secs(3)));
    let broken = anyhow::Error::new(Refused(StatusCode::BAD_GATEWAY));
    assert!(matches!(classify(&broken), Failure::Transient(_)));
    let refused = anyhow::Error::new(Refused(StatusCode::FORBIDDEN));
    assert!(matches!(classify(&refused), Failure::Refused(_)));
}

#[test]
fn each_kind_keeps_its_pace() {
    let delete = Pace::of(PacedKind::Delete);
    for _ in 0..50 {
        let wait = delete.wait();
        assert!(wait >= Duration::from_millis(350) && wait <= Duration::from_millis(600));
    }
    for kind in [PacedKind::Members, PacedKind::Servers] {
        let pace = Pace::of(kind);
        assert_eq!((pace.gap, pace.together), (Duration::from_millis(300), 1));
    }
    assert_eq!((delete.together, delete.quiet), (1, Duration::ZERO));
    let moves = Pace::of(PacedKind::Move);
    assert_eq!(
        (moves.gap, moves.together, moves.quiet),
        (Duration::ZERO, 4, Duration::from_secs(1))
    );
    // Only what no Stop can end gives up waiting.
    assert_eq!((moves.waits, delete.waits), (None, None));
    assert!(Pace::FORWARD.waits.is_some());
}
