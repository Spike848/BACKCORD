//! Developer Portal's requests (`developer_tools`): a request
//! `backcord_discord::developer_portal_paths` allows, Discord's answer brought back
//! under a key.

use super::*;

/// Sends the request, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::DeveloperToolsDev {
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
            let _ = events.send(Event::DeveloperToolsDev {
                key,
                body: Err(error.to_owned()),
            });
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let body = discord
            .developer_tools_dev(&method, &path, body.as_ref())
            .await
            .map_err(|error| format!("{error:#}"));
        let _ = events.send(Event::DeveloperToolsDev { key, body });
    });
    None
}
