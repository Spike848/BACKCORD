//! The "mq8b" plug-ins' reads (Summaries, Server Hub): a GET of a path
//! `backcord_discord::mq8b_paths` allows, its JSON brought back under a
//! key.

use super::*;

/// Reads the path, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Mq8bRead { key, path }) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(error) => {
            let _ = events.send(Event::Mq8bRead {
                key,
                body: Err(error.to_owned()),
            });
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let body = discord
            .mq8b_read(&path)
            .await
            .map_err(|error| format!("{error:#}"));
        let _ = events.send(Event::Mq8bRead { key, body });
    });
    None
}
