//! Bookmarks, as Discord's client keeps them: Bookmark Message saves a
//! message for the account, the inbox's Bookmarks lists those saved, and
//! Remove Bookmark takes one away. Discord keeps them, so they're the same
//! on each of the account's devices. See "Bookmarks" in
//! docs/discord/messages.md.

use super::{account::inbox_message, commands::NOT_DISCORD, *};
use crate::chat::Bookmark;

/// Fetches the bookmarks, or bookmarks a message or takes its bookmark
/// away; gives back any other command.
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
        Command::Discord(DiscordCommand::Bookmark { room, item, saved }) => {
            let ids = discord::parse_room(&room)
                .map(|(_, channel)| channel.to_owned())
                .zip(item.strip_prefix("d:").map(str::to_owned));
            let (Ok(discord), Some((channel, message))) = (discord, ids) else {
                let why = discord.err().unwrap_or(NOT_DISCORD).to_owned();
                let _ = events.send(Event::Bookmarked {
                    item,
                    saved,
                    result: Err(why),
                });
                return None;
            };
            let (discord, events) = (discord.clone(), events.clone());
            tokio::spawn(async move {
                let result = discord
                    .bookmark(&channel, &message, saved)
                    .await
                    .map_err(|error| error.to_string());
                if let Err(error) = &result {
                    tracing::info!(%error, saved, "Discord kept the bookmark as it was");
                }
                let _ = events.send(Event::Bookmarked {
                    item,
                    saved,
                    result,
                });
            });
            None
        }
        command => Some(command),
    }
}

/// The bookmarks among Discord's saved messages, the newest saved first:
/// those with a `due_at` are reminders, which the bookmarks leave out.
pub(super) fn bookmarks(discord: &Discord, saved: &[serde_json::Value]) -> Vec<Bookmark> {
    let mut found: Vec<Bookmark> = saved
        .iter()
        .filter_map(|entry| {
            let data = &entry["save_data"];
            if !data["due_at"].is_null() {
                return None;
            }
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
                item: format!("d:{id}"),
                room,
                message,
            })
        })
        .collect();
    found.sort_by_key(|bookmark| std::cmp::Reverse(bookmark.saved_at));
    found
}
