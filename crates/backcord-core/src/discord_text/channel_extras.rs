//! The "channel_extras" plug-ins' reads (Summaries, Server Hub): a GET of a path
//! `backcord_discord::channel_extras_paths` allows, its JSON brought back under a
//! key.

use super::*;

/// Reads the path, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::ChannelExtrasRead { key, path }) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(error) => {
            let _ = events.send(Event::ChannelExtrasRead {
                key,
                body: Err(error.to_owned()),
            });
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let body = discord
            .channel_extras_read(&path)
            .await
            .map_err(|error| format!("{error:#}"));
        let _ = events.send(Event::ChannelExtrasRead { key, body });
    });
    None
}
