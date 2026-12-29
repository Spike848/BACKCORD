//! The "channel_extras" plug-ins' reads (Summaries, Server Hub): a GET of a path
//! `backcord_discord::channel_extras_paths` allows, its JSON brought back under a
//! key. Channel Health's asks Discord nothing: it's what BACKCORD already
//! knows.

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
        let read = match key.strip_prefix(discord::NEWEST_MESSAGES) {
            Some(guild) => discord.newest_messages(guild).await.map(newest),
            None => discord.channel_extras_read(&path).await,
        };
        let body = read.map_err(|error| format!("{error:#}"));
        let _ = events.send(Event::ChannelExtrasRead { key, body });
    });
    None
}

/// Each channel's newest message by the channel's id, ids as Discord writes
/// them.
fn newest(messages: Vec<(String, u64)>) -> serde_json::Value {
    messages
        .into_iter()
        .map(|(channel, last)| (channel, serde_json::Value::from(last.to_string())))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_messages_come_by_channel_with_ids_as_text() {
        let came = newest(vec![("11".into(), 1_234_567_890_123_456_789)]);
        assert_eq!(came, serde_json::json!({"11": "1234567890123456789"}));
    }
}
