//! Cancella tutto: deletes every message this account sent in a Discord
//! DM or server, one at a time, telling the app how many went after each;
//! see "Cancella tutto" in docs/discord/messages.md. One runs at a time in
//! each place, and its menu stops it. Backy Scanner's selective purge runs
//! here too, through the same deletion, for the messages it lists, and so
//! do Solo media's and Solo testo's runs (`crate::auto_purge`).

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use backcord_discord::service::Purged;

use super::{commands::NOT_DISCORD, *};

/// The places Cancella tutto runs in, each with its stop.
fn running() -> std::sync::MutexGuard<'static, HashMap<String, Arc<AtomicBool>>> {
    static RUNNING: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    RUNNING
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Takes `key` among the places for a run that stops by `stop`, unless
/// one runs there still. A run asked to stop, as switching accounts or
/// signing out asks, ends only after the deletion it's on, which Discord's
/// rate limits can stretch to seconds.
pub(super) fn claim(key: &str, stop: &Arc<AtomicBool>) -> bool {
    let mut running = running();
    if running.contains_key(key) {
        return false;
    }
    running.insert(key.to_owned(), stop.clone());
    true
}

/// Gives `key` back: its run has ended.
pub(super) fn release(key: &str) {
    running().remove(key);
}

/// Why a run can't start where the last one hasn't ended yet. It used to
/// return without a word, and the notice stayed on "starting…" for good.
const STILL_GOING: &str = "The last run here hasn't stopped yet. Try again in a moment.";

/// Starts or stops Cancella tutto, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    match command {
        Command::Discord(DiscordCommand::DeleteAll { place }) => {
            start(place, discord, events);
            None
        }
        Command::Discord(DiscordCommand::StopDeleteAll { place }) => {
            if let Some(stop) = running().get(&place) {
                stop.store(true, Ordering::Relaxed);
            }
            None
        }
        Command::Discord(DiscordCommand::PurgeSent { messages }) => {
            purge_sent(messages, discord, events);
            None
        }
        Command::Discord(DiscordCommand::AutoPurge {
            room,
            mode,
            after,
            others,
        }) => {
            auto_purge(room, mode, after, others, discord, events);
            None
        }
        Command::Discord(DiscordCommand::StopAutoPurge { room }) => {
            if let Some(stop) = running().get(&auto_key(&room)) {
                stop.store(true, Ordering::Relaxed);
            }
            None
        }
        Command::Discord(DiscordCommand::StopPurgeSent) => {
            if let Some(stop) = running().get(SENT_PURGE) {
                stop.store(true, Ordering::Relaxed);
            }
            None
        }
        command => Some(command),
    }
}

/// The name the selective purge runs under among the places.
const SENT_PURGE: &str = "backy:send-trail";

/// Where a place's messages are searched: a server, or a DM's channel.
fn target(place: &str) -> Option<(Option<String>, String)> {
    if let Some(guild) = discord::parse_server(place) {
        return Some((Some(guild.to_owned()), String::new()));
    }
    discord::parse_room(place)
        .filter(|(guild, _)| *guild == discord::DM_GUILD)
        .map(|(_, channel)| (None, channel.to_owned()))
}

fn start(place: String, discord: Result<&Discord, &str>, events: &UnboundedSender<Event>) {
    let ended = |error: &str| Event::DeletedAll {
        place: place.clone(),
        deleted: 0,
        ended: true,
        error: Some(error.to_owned()),
    };
    let (discord, (guild, channel)) = match (discord, target(&place)) {
        (Ok(discord), Some(target)) => (discord.clone(), target),
        (Err(why), _) => {
            let _ = events.send(ended(why));
            return;
        }
        (Ok(_), None) => {
            let _ = events.send(ended(NOT_DISCORD));
            return;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    if !claim(&place, &stop) {
        let _ = events.send(ended(STILL_GOING));
        return;
    }
    let events = events.clone();
    tokio::spawn(async move {
        let progress = {
            let (events, place) = (events.clone(), place.clone());
            move |done: Purged| {
                let _ = events.send(Event::DeletedAll {
                    place: place.clone(),
                    deleted: done.deleted,
                    ended: false,
                    error: None,
                });
            }
        };
        let result = discord
            .delete_own_messages(guild.as_deref(), &channel, &stop, &progress)
            .await;
        running().remove(&place);
        let (deleted, error) = match result {
            Ok(done) => {
                tracing::info!(
                    deleted = done.deleted,
                    skipped = done.skipped,
                    "Cancella tutto ended"
                );
                (done.deleted, None)
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "Cancella tutto stopped");
                (0, Some(error.to_string()))
            }
        };
        let _ = events.send(Event::DeletedAll {
            place,
            deleted,
            ended: true,
            error,
        });
    });
}

/// The name a chat's run of Solo media or Solo testo goes under among the
/// places.
fn auto_key(room: &str) -> String {
    format!("auto-purge:{room}")
}

/// One run of Solo media or Solo testo over the chat `room`
/// (`crate::auto_purge`), telling the app how many went after each; one
/// at a time in each chat.
fn auto_purge(
    room: String,
    mode: crate::auto_purge::PurgeMode,
    after: Option<String>,
    others: bool,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let ended = |error: &str| Event::AutoPurged {
        room: room.clone(),
        mode,
        deleted: 0,
        ended: true,
        newest: None,
        whole: false,
        error: Some(error.to_owned()),
    };
    let channel = discord::parse_room(&room).map(|(_, channel)| channel.to_owned());
    let (discord, channel) = match (discord, channel) {
        (Ok(discord), Some(channel)) => (discord.clone(), channel),
        (Err(why), _) => {
            let _ = events.send(ended(why));
            return;
        }
        (Ok(_), None) => {
            let _ = events.send(ended(NOT_DISCORD));
            return;
        }
    };
    let key = auto_key(&room);
    let stop = Arc::new(AtomicBool::new(false));
    if !claim(&key, &stop) {
        let _ = events.send(ended(STILL_GOING));
        return;
    }
    let keep = match mode {
        crate::auto_purge::PurgeMode::MediaOnly => backcord_discord::purge_kind::Keep::Media,
        crate::auto_purge::PurgeMode::TextOnly => backcord_discord::purge_kind::Keep::Text,
    };
    let events = events.clone();
    tokio::spawn(async move {
        let progress = {
            let (events, room) = (events.clone(), room.clone());
            move |done: Purged| {
                let _ = events.send(Event::AutoPurged {
                    room: room.clone(),
                    mode,
                    deleted: done.deleted,
                    ended: false,
                    newest: None,
                    whole: false,
                    error: None,
                });
            }
        };
        let result = discord
            .purge_kind(&channel, keep, after.as_deref(), others, &stop, &progress)
            .await;
        running().remove(&key);
        let event = match result {
            Ok(ran) => {
                tracing::debug!(
                    deleted = ran.done.deleted,
                    skipped = ran.done.skipped,
                    whole = ran.whole,
                    "a chat's Solo media or Solo testo run ended"
                );
                Event::AutoPurged {
                    room,
                    mode,
                    deleted: ran.done.deleted,
                    ended: true,
                    newest: ran.newest,
                    whole: ran.whole,
                    error: None,
                }
            }
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "a Solo media or Solo testo run stopped"
                );
                Event::AutoPurged {
                    room,
                    mode,
                    deleted: 0,
                    ended: true,
                    newest: None,
                    whole: false,
                    error: Some(error.to_string()),
                }
            }
        };
        let _ = events.send(event);
    });
}

/// Backy Scanner's selective purge: deletes `messages`, by channel and
/// id, telling the app how many went after each; each deleted leaves Send
/// Trail at once.
fn purge_sent(
    messages: Vec<(String, String)>,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) {
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(why) => {
            let _ = events.send(Event::PurgedSent {
                deleted: 0,
                skipped: 0,
                ended: true,
                error: Some(why.to_owned()),
            });
            return;
        }
    };
    let stop = Arc::new(AtomicBool::new(false));
    if !claim(SENT_PURGE, &stop) {
        let _ = events.send(Event::PurgedSent {
            deleted: 0,
            skipped: 0,
            ended: true,
            error: Some(STILL_GOING.to_owned()),
        });
        return;
    }
    let events = events.clone();
    tokio::spawn(async move {
        let progress = {
            let events = events.clone();
            move |done: Purged, id: &str, went: bool| {
                if went {
                    crate::send_trail::remove(id);
                }
                let _ = events.send(Event::PurgedSent {
                    deleted: done.deleted,
                    skipped: done.skipped,
                    ended: false,
                    error: None,
                });
            }
        };
        let result = discord
            .delete_listed_messages(&messages, crate::send_trail::PURGE_GAP, &stop, &progress)
            .await;
        running().remove(SENT_PURGE);
        let (done, error) = match result {
            Ok(done) => {
                tracing::info!(
                    deleted = done.deleted,
                    skipped = done.skipped,
                    "selective purge ended"
                );
                (done, None)
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "selective purge stopped");
                (Purged::default(), Some(error.to_string()))
            }
        };
        let _ = events.send(Event::PurgedSent {
            deleted: done.deleted,
            skipped: done.skipped,
            ended: true,
            error,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_still_running_is_not_claimed_again_until_it_ends() {
        let key = "test:claim-twice";
        let stop = Arc::new(AtomicBool::new(false));
        assert!(claim(key, &stop));
        assert!(!claim(key, &stop), "the run there hasn't ended");
        running().remove(key);
        assert!(claim(key, &stop), "once it ended, it starts again");
        running().remove(key);
    }
}
