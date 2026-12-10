//! Developer Portal's requests (`mr5`): a request
//! `backcord_discord::mr5_paths` allows, Discord's answer brought back
//! under a key.

use super::*;

/// Sends the request, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Mr5Dev {
        key,
        method,
        path,
        body,
    }) = command
    else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(error) => {
            let _ = events.send(Event::Mr5Dev {
                key,
                body: Err(error.to_owned()),
            });
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let body = discord
            .mr5_dev(&method, &path, body.as_ref())
            .await
            .map_err(|error| format!("{error:#}"));
        let _ = events.send(Event::Mr5Dev { key, body });
    });
    None
}
