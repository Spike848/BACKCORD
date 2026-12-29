//! Channel Templates' work: a template's rooms made one at a time, a little
//! apart, each category before its rooms. A 429 waits as long as Discord
//! asks; a room whose answer never came isn't asked for again, as it may
//! have been made. See "Channel Templates" in
//! docs/discord/server-settings.md.

use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use backcord_discord::service::ChannelSettings;

use super::{
    commands::NOT_DISCORD,
    paced::{Failure, Pace, attempt, classify},
    *,
};
use crate::chat::{ChannelKind, PacedKind, PlannedRoom, RoomNotMade};

/// Raised by Stop: a run begun before it makes no more.
static STOPS: AtomicU64 = AtomicU64::new(0);

/// Makes no more, at once: Stop, or the account signed out.
pub(crate) fn stop_now() {
    STOPS.fetch_add(1, Ordering::SeqCst);
}

/// Makes a template's rooms or stops making them, or gives back any other
/// command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let (server, rooms) = match command {
        Command::Discord(DiscordCommand::MakeRooms { server, rooms }) => (server, rooms),
        Command::Discord(DiscordCommand::StopMakingRooms) => {
            stop_now();
            return None;
        }
        command => return Some(command),
    };
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
        let failed = rooms
            .into_iter()
            .map(|room| RoomNotMade {
                name: room.name,
                why: why.clone(),
            })
            .collect();
        let _ = events.send(Event::RoomsMade {
            server,
            done: 0,
            failed,
            ended: true,
        });
        return None;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    let stops = STOPS.load(Ordering::SeqCst);
    tokio::spawn(async move {
        let stopped = || STOPS.load(Ordering::SeqCst) != stops;
        let tell = |done: usize, failed: &[RoomNotMade], ended: bool| {
            let _ = events.send(Event::RoomsMade {
                server: server.clone(),
                done,
                failed: failed.to_vec(),
                ended,
            });
        };
        let make = |room: PlannedRoom, parent: Option<String>| {
            let (discord, guild) = (&discord, &guild);
            async move {
                let settings = ChannelSettings {
                    name: room.name,
                    topic: room.topic,
                    ..ChannelSettings::default()
                };
                discord
                    .stepping_up(|| {
                        discord.create_channel(
                            guild,
                            code(room.kind),
                            parent.as_deref(),
                            None,
                            &settings,
                            &[],
                        )
                    })
                    .await
            }
        };
        run(rooms, Pace::of(PacedKind::Channels), &stopped, make, tell).await;
    });
    None
}

/// Discord's number for a kind of channel.
fn code(kind: ChannelKind) -> u8 {
    match kind {
        ChannelKind::Text => 0,
        ChannelKind::Voice => 2,
        ChannelKind::Category => 4,
        ChannelKind::Announcement => 5,
        ChannelKind::Stage => 13,
        ChannelKind::Forum => 15,
    }
}

/// Makes `rooms` in order with `make`, which is given the id of the category
/// each goes in and gives the new one's, telling after each how far it is.
async fn run<F: Future<Output = anyhow::Result<String>>>(
    rooms: Vec<PlannedRoom>,
    pace: Pace,
    stopped: &(dyn Fn() -> bool + Sync),
    make: impl Fn(PlannedRoom, Option<String>) -> F,
    tell: impl Fn(usize, &[RoomNotMade], bool),
) {
    let mut ids: Vec<Option<String>> = Vec::with_capacity(rooms.len());
    let mut failed: Vec<RoomNotMade> = Vec::new();
    let mut done = 0;
    for (at, room) in rooms.into_iter().enumerate() {
        let parent = room.category.map(|at| ids.get(at).cloned().flatten());
        // Its category wasn't made: loose in the server it would be out of
        // place.
        if parent == Some(None) {
            failed.push(RoomNotMade {
                name: room.name,
                why: "Its category wasn't made.".to_owned(),
            });
            ids.push(None);
            tell(done, &failed, false);
            continue;
        }
        if at > 0 {
            tokio::time::sleep(pace.wait()).await;
        }
        if stopped() {
            break;
        }
        let made = Mutex::new(None);
        let name = room.name.clone();
        let cancelled = AtomicBool::new(false);
        let went = attempt(&pace, stopped, || {
            let asked = make(room.clone(), parent.clone().flatten());
            let (made, cancelled) = (&made, &cancelled);
            async move {
                match asked.await {
                    Ok(id) => {
                        *made.lock().unwrap_or_else(PoisonError::into_inner) = Some(id);
                        Ok(())
                    }
                    Err(error) => {
                        let refused = error.is::<backcord_discord::mfa::Cancelled>();
                        cancelled.store(refused, Ordering::SeqCst);
                        Err(match classify(&error) {
                            // Asked again, it could be made twice.
                            Failure::Transient(why) | Failure::Lost(why) => Failure::Refused(why),
                            other => other,
                        })
                    }
                }
            }
        })
        .await;
        match went {
            Ok(()) => done += 1,
            Err(None) => break,
            Err(Some(why)) => {
                tracing::warn!(%why, "a template's room wasn't made");
                failed.push(RoomNotMade { name, why });
            }
        }
        ids.push(made.into_inner().unwrap_or_else(PoisonError::into_inner));
        // The two-factor question refused: it would come again for each.
        if cancelled.into_inner() {
            break;
        }
        tell(done, &failed, false);
    }
    tell(done, &failed, true);
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, time::Duration};

    use super::*;

    const QUICK: Pace = Pace {
        gap: Duration::ZERO,
        jitter: Duration::ZERO,
        backoff: Duration::ZERO,
        ..Pace::of(PacedKind::Channels)
    };

    fn room(kind: ChannelKind, name: &str, category: Option<usize>) -> PlannedRoom {
        PlannedRoom {
            kind,
            name: name.into(),
            topic: String::new(),
            category,
        }
    }

    fn template() -> Vec<PlannedRoom> {
        vec![
            room(ChannelKind::Category, "Good", None),
            room(ChannelKind::Text, "chat", Some(0)),
            room(ChannelKind::Category, "Bad", None),
            room(ChannelKind::Voice, "Lounge", Some(2)),
            room(ChannelKind::Text, "last", None),
        ]
    }

    /// Runs the template, refusing "Bad", and stopping once `until` were
    /// asked for: what was asked for, and the last word of it.
    async fn ran(until: usize) -> (Vec<(String, Option<String>)>, (usize, Vec<RoomNotMade>)) {
        let asked = Mutex::new(Vec::new());
        let last = RefCell::new(None);
        let stopped = || asked.lock().unwrap().len() >= until;
        run(
            template(),
            QUICK,
            &stopped,
            |room, parent| {
                asked.lock().unwrap().push((room.name.clone(), parent));
                async move {
                    if room.name == "Bad" {
                        anyhow::bail!("No");
                    }
                    Ok(format!("id-{}", room.name))
                }
            },
            |done, failed, ended| {
                if ended {
                    last.replace(Some((done, failed.to_vec())));
                }
            },
        )
        .await;
        (asked.into_inner().unwrap(), last.into_inner().unwrap())
    }

    #[tokio::test]
    async fn rooms_go_in_their_new_category_and_not_without_it() {
        let (asked, (done, failed)) = ran(usize::MAX).await;
        let asked: Vec<_> = asked
            .iter()
            .map(|(name, parent)| (name.as_str(), parent.as_deref()))
            .collect();
        assert_eq!(
            asked,
            [
                ("Good", None),
                ("chat", Some("id-Good")),
                ("Bad", None),
                ("last", None),
            ]
        );
        assert_eq!(done, 3);
        let failed: Vec<_> = failed.iter().map(|room| room.name.as_str()).collect();
        assert_eq!(failed, ["Bad", "Lounge"]);
    }

    #[tokio::test]
    async fn stop_makes_no_more() {
        let (asked, (done, _)) = ran(1).await;
        assert_eq!(asked.len(), 1);
        assert!(done <= 1);
    }
}
