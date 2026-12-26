//! Change HypeSquad (Plugins): joins a HypeSquad house, or leaves
//! HypeSquad, for this account.

use super::*;

/// Sets the account's HypeSquad house, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Hypesquad(house)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(error) => {
            let _ = events.send(Event::HypesquadSet {
                house,
                error: Some(error.to_owned()),
            });
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let error = discord
            .set_hypesquad(house)
            .await
            .err()
            .map(|error| format!("{error:#}"));
        let _ = events.send(Event::HypesquadSet { house, error });
    });
    None
}
