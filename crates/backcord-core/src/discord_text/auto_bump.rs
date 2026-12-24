//! Auto-bump, an Extra Feature: DISBOARD's `/bump` sent as this account in
//! the channel the person chose, two hours after the last and a few random
//! minutes more, only while Discord is connected. Sending it and reading
//! DISBOARD's answer is `backcord_discord::auto_bump`'s; when is this.
//! See docs/discord/messages.md, "Auto-bump".

use std::{sync::LazyLock, time::Duration};

use backcord_discord::{
    auto_bump::{self, Outcome},
    service::{Discord, Status},
};
use tokio::sync::{mpsc::UnboundedSender, watch};

use super::Done;
use crate::{chat::AutoBumpStatus, clock::now_ms};

/// What the person set: the channel, by id, the account that set it, and
/// when it was last bumped, in Unix milliseconds, as the window keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoBump {
    pub channel: String,
    /// The Discord account that set it up, by its id: it bumps as that one
    /// alone. None for one kept from before accounts were told apart, which
    /// waits until it's set again.
    pub user: Option<String>,
    pub last_ms: Option<u64>,
}

impl AutoBump {
    /// Whether it bumps while `user` is the account connected.
    fn runs_for(&self, user: Option<&str>) -> bool {
        self.user.is_some() && self.user.as_deref() == user
    }
}

/// Why it waits while another account is connected than the one it's for.
const NOT_THIS_ACCOUNT: &str = "Paused: Auto-bump runs only for the account that set it up. Turn it off and on again to use this one.";

/// Auto-bump as the window last set it: none while it's off, as it starts.
static WANTED: LazyLock<watch::Sender<Option<AutoBump>>> =
    LazyLock::new(|| watch::Sender::new(None));

/// The random minutes added to each wait, in milliseconds: one to five.
const JITTER_MS: std::ops::RangeInclusive<u64> = 60_000..=300_000;
/// The longest single sleep: a computer asleep past the time bumps soon
/// after it wakes.
const STEP: Duration = Duration::from_secs(60);

/// Turns Auto-bump on in a channel, or off with none. A change starts it
/// again from the time it holds.
pub fn set(wanted: Option<AutoBump>) {
    WANTED.send_if_modified(|now| {
        let changed = *now != wanted;
        *now = wanted;
        changed
    });
}

/// Notes in `wanted` when `setup` last bumped, so the task a switch of
/// account starts waits from it. Nobody is woken: the task that bumped goes
/// on with its own time.
fn remember(wanted: &watch::Sender<Option<AutoBump>>, setup: &AutoBump, last_ms: Option<u64>) {
    wanted.send_if_modified(|now| {
        if let Some(now) = now
            && now.channel == setup.channel
            && now.user == setup.user
        {
            now.last_ms = last_ms;
        }
        false
    });
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn jitter() -> u64 {
    rand::random_range(JITTER_MS)
}

/// When the first bump is due: two hours after the last one, or now when
/// that's past or there was none, then `jitter_ms` more.
pub fn first_due(last_ms: Option<u64>, now_ms: u64, jitter_ms: u64) -> u64 {
    let due = last_ms.map_or(now_ms, |last| {
        last.saturating_add(millis(auto_bump::EVERY)).max(now_ms)
    });
    due.saturating_add(jitter_ms)
}

/// What follows a bump's `outcome` at `now_ms`, after the last one at
/// `last_ms`: the status to show, with when the next is due, none to stop.
pub fn after(
    outcome: Outcome,
    last_ms: Option<u64>,
    now_ms: u64,
    jitter_ms: u64,
) -> AutoBumpStatus {
    let in_ms = |wait: Duration| Some(now_ms.saturating_add(millis(wait)));
    let mut status = AutoBumpStatus {
        last_ms,
        ..AutoBumpStatus::default()
    };
    match outcome {
        Outcome::Bumped => {
            status.last_ms = Some(now_ms);
            status.next_ms = in_ms(auto_bump::EVERY + Duration::from_millis(jitter_ms));
        }
        // After the time DISBOARD said, and the few random minutes.
        Outcome::TooEarly(Some(left)) => {
            status.next_ms = in_ms(left + Duration::from_millis(jitter_ms));
        }
        Outcome::TooEarly(None) => status.next_ms = in_ms(auto_bump::RETRY),
        // Something else: what DISBOARD said shows, and the next waits as
        // after a bump, rather than asking again soon.
        Outcome::Answered(said) => {
            status.answer = Some(said);
            status.next_ms = in_ms(auto_bump::EVERY + Duration::from_millis(jitter_ms));
        }
        Outcome::Unusable(why) => status.error = Some(why.to_owned()),
        Outcome::Failed(why) => {
            status.error = Some(why);
            status.next_ms = in_ms(auto_bump::RETRY);
        }
    }
    status
}

/// Auto-bump's task, for as long as the account is linked: it follows
/// [`set`], and reports each change of its status as [`Done::AutoBump`].
pub(super) async fn run(discord: Discord, done: UnboundedSender<Done>) {
    let mut wanted = WANTED.subscribe();
    loop {
        let setup = wanted.borrow_and_update().clone();
        tokio::select! {
            changed = wanted.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            () = keep(&discord, setup, &done) => {
                if wanted.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Bumps in `setup`'s channel when due, for as long as it can; with none,
/// says it's off.
async fn keep(discord: &Discord, setup: Option<AutoBump>, done: &UnboundedSender<Done>) {
    let report = |status: &AutoBumpStatus| {
        let _ = done.send(Done::AutoBump(status.clone()));
    };
    let Some(setup) = setup else {
        report(&AutoBumpStatus::default());
        return;
    };
    let mut status = AutoBumpStatus {
        last_ms: setup.last_ms,
        next_ms: Some(first_due(setup.last_ms, now_ms(), jitter())),
        ..AutoBumpStatus::default()
    };
    report(&status);
    let mut snapshots = discord.snapshots();
    // Checked as soon as Discord is connected, so a channel it can't go to
    // says so at once rather than when it's due.
    online(&mut snapshots).await;
    // Each account has a task of its own, so whose this is stays the same.
    let this_account = setup.runs_for(snapshots.borrow().user_id.as_deref());
    if !this_account {
        report(&AutoBumpStatus {
            last_ms: setup.last_ms,
            error: Some(NOT_THIS_ACCOUNT.to_owned()),
            ..AutoBumpStatus::default()
        });
        return;
    }
    if let Err(outcome @ Outcome::Unusable(_)) = discord.bump_target(&setup.channel).await {
        report(&after(outcome, status.last_ms, now_ms(), 0));
        return;
    }
    while let Some(due) = status.next_ms {
        loop {
            let now = now_ms();
            if now >= due {
                break;
            }
            tokio::time::sleep(Duration::from_millis(due - now).min(STEP)).await;
        }
        online(&mut snapshots).await;
        let outcome = discord.bump(&setup.channel).await;
        tracing::info!(?outcome, "auto-bump");
        status = after(outcome, status.last_ms, now_ms(), jitter());
        remember(&WANTED, &setup, status.last_ms);
        report(&status);
    }
}

/// Waits until Discord is connected.
async fn online(
    snapshots: &mut watch::Receiver<std::sync::Arc<backcord_discord::service::Snapshot>>,
) {
    // The service ending stops this with it.
    if snapshots
        .wait_for(|snapshot| snapshot.status == Status::Online)
        .await
        .is_err()
    {
        std::future::pending::<()>().await;
    }
}

/// The task, stopped as the account it bumps with is.
pub(super) struct Task(tokio::task::JoinHandle<()>);

impl Task {
    pub(super) fn start(discord: Discord, done: UnboundedSender<Done>) -> Self {
        Self(tokio::spawn(run(discord, done)))
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;
    const MINUTE: u64 = 60_000;

    #[test]
    fn off_unless_turned_on() {
        assert_eq!(*WANTED.borrow(), None);
        assert_eq!(AutoBumpStatus::default().next_ms, None);
    }

    #[test]
    fn it_bumps_only_as_the_account_that_set_it_up() {
        let mut setup = AutoBump {
            channel: "1400000000000000102".into(),
            user: Some("1".into()),
            last_ms: None,
        };
        assert!(setup.runs_for(Some("1")));
        assert!(!setup.runs_for(Some("2")), "another account");
        assert!(!setup.runs_for(None));
        // Kept from before accounts were told apart.
        setup.user = None;
        assert!(!setup.runs_for(Some("1")));
        assert!(!setup.runs_for(None));
    }

    #[test]
    fn a_bump_is_remembered_for_the_next_task_and_wakes_none() {
        let setup = AutoBump {
            channel: "1400000000000000102".into(),
            user: Some("1".into()),
            last_ms: None,
        };
        let wanted = watch::Sender::new(Some(setup.clone()));
        let running = wanted.subscribe();
        remember(&wanted, &setup, Some(HOUR));
        assert!(!running.has_changed().expect("the sender is here"));
        let next = wanted.borrow().clone().expect("still on");
        assert_eq!(next.last_ms, Some(HOUR));
        // Set for another account meanwhile: that one's time isn't this.
        let other = AutoBump {
            user: Some("2".into()),
            ..setup.clone()
        };
        wanted.send_replace(Some(other.clone()));
        remember(&wanted, &setup, Some(HOUR));
        assert_eq!(*wanted.borrow(), Some(other));
    }

    #[test]
    fn the_first_waits_two_hours_from_the_last_and_the_random_minutes() {
        let now = 10 * HOUR;
        // Never bumped: a few minutes from now.
        assert_eq!(first_due(None, now, 3 * MINUTE), now + 3 * MINUTE);
        // Bumped half an hour ago: an hour and a half on, and the minutes.
        assert_eq!(
            first_due(Some(now - 30 * MINUTE), now, MINUTE),
            now + 90 * MINUTE + MINUTE
        );
        // Long ago: as if never.
        assert_eq!(
            first_due(Some(now - 5 * HOUR), now, 2 * MINUTE),
            now + 2 * MINUTE
        );
        assert!(JITTER_MS.contains(&jitter()));
    }

    #[test]
    fn each_answer_sets_when_the_next_goes() {
        let now = 10 * HOUR;
        let bumped = after(Outcome::Bumped, None, now, 4 * MINUTE);
        assert_eq!(bumped.last_ms, Some(now));
        assert_eq!(bumped.next_ms, Some(now + 2 * HOUR + 4 * MINUTE));
        assert_eq!(bumped.error, None);
        // Too early: after the time DISBOARD said, kept last bump.
        let early = after(
            Outcome::TooEarly(Some(Duration::from_secs(87 * 60))),
            Some(now - HOUR),
            now,
            MINUTE,
        );
        assert_eq!(early.last_ms, Some(now - HOUR));
        assert_eq!(early.next_ms, Some(now + 88 * MINUTE));
        // Unreadable, or failed: half an hour on.
        assert_eq!(
            after(Outcome::TooEarly(None), None, now, MINUTE).next_ms,
            Some(now + 30 * MINUTE)
        );
        let failed = after(Outcome::Failed("no".into()), None, now, MINUTE);
        assert_eq!(failed.next_ms, Some(now + 30 * MINUTE));
        assert_eq!(failed.error.as_deref(), Some("no"));
        // A channel it can't go to stops it, saying why.
        let unusable = after(Outcome::Unusable(auto_bump::NO_DISBOARD), None, now, MINUTE);
        assert_eq!(unusable.next_ms, None);
        assert_eq!(unusable.error.as_deref(), Some(auto_bump::NO_DISBOARD));
        let said = after(Outcome::Answered("Hm.".into()), None, now, MINUTE);
        assert_eq!(said.answer.as_deref(), Some("Hm."));
        assert_eq!(said.next_ms, Some(now + 2 * HOUR + MINUTE));
    }
}
