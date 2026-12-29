//! Bookmarks and reminders, as Discord's client keeps them: Bookmark
//! Message saves a message for the account, Remind Me saves it with a time
//! it's due, the inbox's Bookmarks and Reminders list them, and Remove
//! Bookmark or Mark Complete takes one away. Discord keeps them, so they're
//! the same on each of the account's devices, and tells of each change
//! with SAVED_MESSAGE_CREATE and SAVED_MESSAGE_DELETE. See "Bookmarks" and
//! "Reminders" in docs/discord/messages.md.

use super::{account::inbox_message, commands::NOT_DISCORD, *};
use crate::chat::Bookmark;

/// Fetches the bookmarks, bookmarks a message or takes its bookmark away, or
/// reads what this computer alone keeps of them; gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    match command {
        Command::Discord(DiscordCommand::Bookmarks) => {
            let discord = match discord {
                Ok(discord) => discord.clone(),
                Err(why) => {
                    let _ = events.send(Event::Bookmarks(Err(why.to_owned())));
                    return None;
                }
            };
            let events = events.clone();
            tokio::spawn(async move {
                let result = discord
                    .saved_messages()
                    .await
                    .map(|saved| bookmarks(&discord, &saved))
                    .map_err(|error| error.to_string());
                if let Err(error) = &result {
                    tracing::warn!(%error, "could not load the bookmarks");
                }
                let _ = events.send(Event::Bookmarks(result));
            });
            None
        }
        Command::Discord(DiscordCommand::Bookmark {
            room,
            item,
            saved,
            due_at,
        }) => {
            let ids = discord::parse_room(&room)
                .map(|(_, channel)| channel.to_owned())
                .zip(item.strip_prefix("d:").map(str::to_owned));
            let (Ok(discord), Some((channel, message))) = (discord, ids) else {
                let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
                let _ = events.send(Event::Bookmarked {
                    item,
                    saved,
                    due_at,
                    result: Err(why),
                });
                return None;
            };
            let (discord, events) = (discord.clone(), events.clone());
            tokio::spawn(async move {
                let result = match due_at.filter(|_| saved).map(iso) {
                    Some(due) => discord.remind(&channel, &message, &due).await,
                    None => discord.bookmark(&channel, &message, saved).await,
                }
                .map_err(|error| error.to_string());
                if let Err(error) = &result {
                    tracing::info!(%error, saved, "Discord kept the bookmark as it was");
                }
                let _ = events.send(Event::Bookmarked {
                    item,
                    saved,
                    due_at,
                    result,
                });
            });
            None
        }
        Command::Discord(DiscordCommand::KeptBookmarks(number)) => {
            read_kept(events, crate::application::kept_privately, move |kept| {
                Event::KeptBookmarks { number, kept }
            });
            None
        }
        Command::Discord(DiscordCommand::KeptShelf(number)) => {
            read_kept(events, crate::application::kept_shelf, move |kept| {
                Event::KeptShelf { number, kept }
            });
            None
        }
        Command::Discord(DiscordCommand::KeptToDo(number)) => {
            read_kept(events, crate::application::kept_to_do, move |kept| {
                Event::KeptToDo { number, kept }
            });
            None
        }
        Command::Discord(DiscordCommand::KeptScheduled(number)) => {
            read_kept(events, crate::application::kept_scheduled, move |kept| {
                Event::KeptScheduled { number, kept }
            });
            None
        }
        command => Some(command),
    }
}

/// Reads what the disk keeps with `read`, on a thread that may wait for it,
/// and sends it as `event` says: none of it when another login came
/// meanwhile, whose it may be.
fn read_kept<T: Send + 'static>(
    events: &UnboundedSender<Event>,
    read: fn() -> Option<T>,
    event: impl FnOnce(Option<T>) -> Event + Send + 'static,
) {
    let events = events.clone();
    let session = backcord_discord::cache::current_session();
    tokio::task::spawn_blocking(move || {
        let kept = read().filter(|_| backcord_discord::cache::current_session() == session);
        let _ = events.send(event(kept));
    });
}

/// Discord's saved messages, bookmarks and reminders, the newest saved
/// first.
pub(super) fn bookmarks(discord: &Discord, saved: &[serde_json::Value]) -> Vec<Bookmark> {
    let mut found: Vec<Bookmark> = saved
        .iter()
        .filter_map(|entry| bookmark(discord, entry))
        .collect();
    found.sort_by_key(|bookmark| std::cmp::Reverse(bookmark.saved_at));
    found
}

/// A saved message as Discord gives it, its `message` and `save_data`: a
/// bookmark, or with `due_at` a reminder.
fn bookmark(discord: &Discord, entry: &serde_json::Value) -> Option<Bookmark> {
    let data = &entry["save_data"];
    let channel = data["channel_id"].as_str()?;
    let id = data["message_id"].as_str()?;
    let guild = data["guild_id"].as_str().unwrap_or(discord::DM_GUILD);
    let room = discord::room_id(guild, channel);
    let message = entry["message"]
        .is_object()
        .then(|| inbox_message(discord, &entry["message"], Some(&room)))
        .flatten();
    Some(Bookmark {
        saved_at: data["saved_at"]
            .as_str()
            .and_then(backcord_discord::message::iso_ms)
            .unwrap_or_else(|| backcord_discord::message::snowflake_ms(id)),
        due_at: data["due_at"]
            .as_str()
            .and_then(backcord_discord::message::iso_ms),
        item: format!("d:{id}"),
        room,
        message,
    })
}

/// SAVED_MESSAGE_CREATE and SAVED_MESSAGE_DELETE, as the app takes them;
/// gives back any other live event.
pub(super) fn live(live: Live, discord: &Discord, events: &UnboundedSender<Event>) -> Option<Live> {
    let (item, saved) = match live {
        Live::SavedMessage(entry) => {
            let saved = bookmark(discord, &entry)?;
            (saved.item.clone(), Some(saved))
        }
        Live::SavedMessageDeleted { message, .. } => (format!("d:{message}"), None),
        live => return Some(live),
    };
    let _ = events.send(Event::SavedMessage { item, saved });
    None
}

/// A time in Unix milliseconds as Discord takes it, ISO 8601 in UTC.
fn iso(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(i64::try_from(ms).unwrap_or(i64::MAX))
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
