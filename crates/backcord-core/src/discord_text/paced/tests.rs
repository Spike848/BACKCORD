//! Paced bulk actions against a stand-in for Discord that answers some
//! requests with 429s, 500s and network failures before taking them.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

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
            Self::Unreachable => Failure::Transient("Can't reach Discord.".into()),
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
    bulk_calls: AtomicUsize,
    requests: AtomicUsize,
}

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
        self.next(user)?;
        self.moved.lock().unwrap().push((user.to_owned(), change));
        Ok(())
    }

    async fn notify(&self, guild: &str, _change: NotificationChange) -> Result<(), Failure> {
        self.next(guild)?;
        self.muted.lock().unwrap().push(guild.to_owned());
        Ok(())
    }
}

/// No pause between steps, and a millisecond's after a failure, so the
/// tests take no time.
const QUICK: Pace = Pace {
    gap: Duration::ZERO,
    jitter: Duration::ZERO,
    backoff: Duration::from_millis(1),
};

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
    let heard = AtomicUsize::new(0);
    let report = run(fake, steps, QUICK, now(), &|| false, &|_, _, _| {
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
    let steps: Vec<PacedStep> = (0..60)
        .map(|user| PacedStep::Member {
            server: "discord:10".into(),
            user: user.to_string(),
            change: MemberChange::Move(Some("discord:10:13".into())),
        })
        .collect();
    for user in (0..60).step_by(7) {
        fake.trouble(&user.to_string(), &[Trouble::TooMany(1)]);
    }
    fake.trouble("30", &[Trouble::Broken, Trouble::Unreachable]);
    let (report, heard) = run_quick(&fake, steps).await;
    assert_eq!((report.done, report.total, heard), (60, 60, 60));
    assert!(report.failures.is_empty());
    let moved = fake.moved.into_inner().unwrap();
    assert_eq!(moved.len(), 60);
    assert!(
        moved
            .iter()
            .all(|(_, change)| *change == MemberChange::Move(Some("discord:10:13".into())))
    );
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
    assert_eq!(Pace::of(PacedKind::Move).gap, Duration::from_millis(450));
}
