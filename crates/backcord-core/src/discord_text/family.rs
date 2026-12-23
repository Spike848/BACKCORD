//! Family Center, as Discord's settings read and change it: the links and
//! the week's activity, the code a teen shows, and a link asked for,
//! answered or ended. See "Family Center" in docs/discord/README.md.

use std::time::Duration;

use backcord_discord::{api, service::Live};

use super::*;
use crate::chat::{FamilyAnswer, FamilyAsk, FamilyFailure};

/// The longest a code's end is waited for: Discord's last minutes.
const LONGEST_CODE: u64 = 24 * 60 * 60 * 1000;

/// Carries out a command of Family Center's, or gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Family(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::Family(failed(ask, why)));
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let answer = run(ask, discord).await;
        let expires = match &answer {
            FamilyAnswer::Code {
                result: Ok(code), ..
            } => Some(code.expires),
            _ => None,
        };
        let _ = events.send(Event::Family(answer));
        if let Some(expires) = expires {
            // Waiting for a code's end doesn't keep the window's events open.
            let later = events.downgrade();
            drop(events);
            let left = expires.saturating_sub(crate::clock::now_ms());
            tokio::time::sleep(Duration::from_millis(left.min(LONGEST_CODE))).await;
            if let Some(events) = later.upgrade() {
                let _ = events.send(Event::Family(FamilyAnswer::CodeExpired { expires }));
            }
        }
    });
    None
}

/// Tells the page a link may have changed, or gives back any other event.
pub(super) fn live(live: Live, events: &UnboundedSender<Event>) -> Option<Live> {
    if !matches!(live, Live::FamilyLinks) {
        return Some(live);
    }
    let _ = events.send(Event::Family(FamilyAnswer::Changed));
    None
}

fn failed(ask: FamilyAsk, why: &str) -> FamilyAnswer {
    let failure = || FamilyFailure {
        why: why.to_owned(),
        refused: false,
    };
    match ask {
        FamilyAsk::Overview { serial } => FamilyAnswer::Overview {
            serial,
            result: Err(failure()),
        },
        FamilyAsk::Code { serial } => FamilyAnswer::Code {
            serial,
            result: Err(failure()),
        },
        FamilyAsk::Change { serial, .. } => FamilyAnswer::Change {
            serial,
            result: Err(why.to_owned()),
        },
    }
}

async fn run(ask: FamilyAsk, discord: Discord) -> FamilyAnswer {
    let failure = |error: anyhow::Error| FamilyFailure {
        refused: api::forbidden(&error),
        why: error.to_string(),
    };
    match ask {
        FamilyAsk::Overview { serial } => FamilyAnswer::Overview {
            serial,
            result: discord.family_center().await.map_err(failure),
        },
        FamilyAsk::Code { serial } => FamilyAnswer::Code {
            serial,
            result: discord.family_link_code().await.map_err(failure),
        },
        FamilyAsk::Change { serial, change } => FamilyAnswer::Change {
            serial,
            result: discord
                .change_family_link(&change)
                .await
                .map_err(|error| error.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::commands::NOT_DISCORD;
    use super::*;

    #[tokio::test]
    async fn without_discord_it_fails_with_why() {
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let rest = command(
            Command::Discord(DiscordCommand::Family(FamilyAsk::Code { serial: 4 })),
            Err(NOT_DISCORD),
            &events,
        );
        assert!(rest.is_none());
        assert!(matches!(
            received.recv().await,
            Some(Event::Family(FamilyAnswer::Code { serial: 4, result: Err(failure) }))
                if failure.why == NOT_DISCORD && !failure.refused
        ));
    }

    #[tokio::test]
    async fn only_its_own_live_event_reaches_the_page() {
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        assert!(live(Live::Names, &events).is_some());
        assert!(live(Live::FamilyLinks, &events).is_none());
        assert!(matches!(
            received.recv().await,
            Some(Event::Family(FamilyAnswer::Changed))
        ));
    }
}
