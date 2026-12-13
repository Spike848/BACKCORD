//! Summon Henchmen's "react with all": a henchman, one of the person's
//! other saved accounts, adds or takes back every reaction a message has,
//! with its own login. It first asks for the channel: an account that
//! can't see it (not in the server, not in the group) does nothing. Then
//! it tries every emoji, other servers' custom ones too: Discord lets
//! anyone add to a reaction already there, Nitro or not. One Discord
//! refuses is logged and skipped. It goes calmly: one reaction after
//! another, a pause of 0.8 to 1.5 s between them, at random, as a person
//! would; a 429 waits as long as Discord says and goes again, a few times
//! at most. The henchmen start one after another too (`starts`).

use std::ops::Range;
use std::time::Duration;

use anyhow::Result;
use rand::Rng;

use crate::api::{Api, Refused};

/// How many times one reaction goes again after a 429, and the wait when
/// Discord doesn't say how long.
const PATIENCE: u32 = 5;
const BACKOFF: Duration = Duration::from_secs(2);

/// The pause between one henchman's reactions, in ms.
pub const PAUSE_MS: Range<u64> = 800..1_501;
/// The wait between one henchman's start and the next's, in ms.
pub const STAGGER_MS: Range<u64> = 500..2_001;

/// What one henchman did: the reactions that went, and those Discord
/// refused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reacted {
    pub done: u32,
    pub refused: u32,
}

/// Where the logs of "react with all" go.
const LOG: &str = "backcord::henchmen";

/// The pause before a henchman's next reaction: 0.8 to 1.5 s, at random.
pub fn pause(rng: &mut impl Rng) -> Duration {
    Duration::from_millis(rng.random_range(PAUSE_MS))
}

/// When each of `henchmen` starts, from now: the first at once, each
/// other 0.5 to 2 s after the one before, at random.
pub fn starts(henchmen: usize, rng: &mut impl Rng) -> Vec<Duration> {
    let mut at = Duration::ZERO;
    (0..henchmen)
        .map(|place| {
            if place > 0 {
                at += Duration::from_millis(rng.random_range(STAGGER_MS));
            }
            at
        })
        .collect()
}

/// The account with `token` (`who`, for the log) adds, or with `add`
/// false takes back, each of `emojis` (as Discord's API takes them) on the
/// message `message` of `channel`, one after another with a pause
/// between. None when it can't see the channel; an error only when its
/// login no longer works or Discord fails.
pub async fn react_all(
    who: &str,
    token: &str,
    channel: &str,
    message: &str,
    emojis: &[String],
    add: bool,
) -> Result<Option<Reacted>> {
    let api = Api::new(token.to_owned())?;
    if let Err(error) = api.channel(channel).await {
        return match refused(&error) {
            Some(status) if status != 401 => {
                tracing::info!(target: LOG, who, status, "a henchman can't see the channel");
                Ok(None)
            }
            _ => Err(error),
        };
    }
    tracing::info!(target: LOG, who, ?emojis, add, "a henchman starts reacting");
    let mut reacted = Reacted::default();
    for (place, emoji) in emojis.iter().map(String::as_str).enumerate() {
        if place > 0 {
            // Bound first: the thread's generator can't be held across the wait.
            let wait = pause(&mut rand::rng());
            tokio::time::sleep(wait).await;
        }
        let mut tries = 0;
        loop {
            match api.react(channel, message, emoji, add).await {
                Ok(()) => {
                    reacted.done += 1;
                    break;
                }
                Err(error) if slowed(&error) && tries < PATIENCE => {
                    tries += 1;
                    let wait = crate::api::slow_down(&error).unwrap_or(BACKOFF);
                    tokio::time::sleep(wait.min(crate::limits::MAX_WAIT)).await;
                }
                // A 429 still there after PATIENCE tries is skipped too.
                Err(error) if refused(&error).is_some_and(|status| status != 401) => {
                    tracing::info!(
                        target: LOG,
                        who,
                        emoji,
                        status = refused(&error),
                        error = format!("{error:#}"),
                        "Discord refused a henchman's reaction"
                    );
                    reacted.refused += 1;
                    break;
                }
                Err(error) => return Err(error),
            }
        }
    }
    tracing::info!(target: LOG, who, ?reacted, "a henchman is done");
    Ok(Some(reacted))
}

/// Whether Discord asked to wait: a 429, or a limit that holds longer than
/// BACKCORD waits on its own.
fn slowed(error: &anyhow::Error) -> bool {
    refused(error) == Some(429) || crate::api::slow_down(error).is_some()
}

/// The status Discord refused a request with, if it did.
fn refused(error: &anyhow::Error) -> Option<u16> {
    error
        .downcast_ref::<Refused>()
        .map(|refused| refused.0.as_u16())
        .filter(|status| (400..500).contains(status))
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;

    use super::*;

    /// The pause between reactions stays within 0.8 to 1.5 s, and isn't
    /// always the same.
    #[test]
    fn a_henchman_pauses_between_reactions_with_jitter() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let pauses: Vec<Duration> = (0..200).map(|_| pause(&mut rng)).collect();
        for wait in &pauses {
            assert!(
                (Duration::from_millis(800)..=Duration::from_millis(1_500)).contains(wait),
                "{wait:?}"
            );
        }
        assert!(pauses.iter().any(|wait| *wait != pauses[0]), "jittered");
    }

    /// The henchmen start one after another: the first at once, each next
    /// 0.5 to 2 s after the one before.
    #[test]
    fn henchmen_start_staggered() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(11);
        assert!(starts(0, &mut rng).is_empty());
        assert_eq!(starts(1, &mut rng), [Duration::ZERO]);
        let at = starts(20, &mut rng);
        assert_eq!(at.len(), 20);
        assert_eq!(at[0], Duration::ZERO);
        let gaps: Vec<Duration> = at.windows(2).map(|pair| pair[1] - pair[0]).collect();
        for gap in &gaps {
            assert!(
                (Duration::from_millis(500)..=Duration::from_millis(2_000)).contains(gap),
                "{gap:?}"
            );
        }
        assert!(gaps.iter().any(|gap| *gap != gaps[0]), "jittered");
    }
}
