//! The inbox's For You: Discord's notification center, its items read,
//! marked read and taken away. See "For You" in docs/discord/messages.md.

use super::*;
use crate::chat::ForYou;

/// The most of an item's own words that show.
const BODY_KEPT: usize = 400;

/// Carries out a command of For You; gives back any other.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    match command {
        Command::Discord(DiscordCommand::ForYou) => {
            let discord = match discord {
                Ok(discord) => discord.clone(),
                Err(why) => {
                    let _ = events.send(Event::ForYou(Err(why.to_owned())));
                    return None;
                }
            };
            let events = events.clone();
            tokio::spawn(async move {
                let result = discord
                    .notification_items()
                    .await
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|value| item(&discord, value))
                            .collect()
                    })
                    .map_err(|error| error.to_string());
                if let Err(error) = &result {
                    tracing::warn!(%error, "could not load For You");
                }
                let _ = events.send(Event::ForYou(result));
            });
            None
        }
        // A failure is only logged: the next load shows them as Discord
        // has them.
        Command::Discord(DiscordCommand::ReadForYou(id)) => {
            if let Ok(discord) = discord.cloned() {
                tokio::spawn(async move {
                    if let Err(error) = discord.read_notification_item(&id).await {
                        tracing::info!(%error, "could not mark a For You item read");
                    }
                });
            }
            None
        }
        Command::Discord(DiscordCommand::RemoveForYou(id)) => {
            if let Ok(discord) = discord.cloned() {
                tokio::spawn(async move {
                    if let Err(error) = discord.delete_notification_item(&id).await {
                        tracing::info!(%error, "could not remove a For You item");
                    }
                });
            }
            None
        }
        command => Some(command),
    }
}

/// An item as For You lists it; none for one with nothing to say.
fn item(discord: &Discord, value: &serde_json::Value) -> Option<ForYou> {
    let mut item = read(value)?;
    if !item.said.is_empty() {
        let place = item
            .message
            .as_ref()
            .and_then(|(room, _)| discord::parse_room(room))
            .map_or(discord::DM_GUILD, |(guild, _)| guild);
        let snapshot = discord.snapshots().borrow().clone();
        let server = snapshot
            .servers
            .iter()
            .find(|server| server.id == place)
            .map(|server| &*server.server);
        let (said, _) = super::render::rendered(discord, server, &item.said);
        item.said = crate::chat::notification_text(&said);
    }
    if item.picture.is_none() {
        item.picture = item.user.as_deref().map(|user| discord.avatar(None, user));
    }
    Some(item)
}

/// What Discord gives of an item, its message's words as they were sent.
fn read(value: &serde_json::Value) -> Option<ForYou> {
    let id = value["id"].as_str()?;
    // Discord bolds the names in its words.
    let body: String = value["body"]
        .as_str()?
        .replace("**", "")
        .trim()
        .chars()
        .take(BODY_KEPT)
        .collect();
    if body.is_empty() {
        return None;
    }
    let guild = value["guild_id"].as_str().unwrap_or(discord::DM_GUILD);
    let message = value["message_channel_id"]
        .as_str()
        .zip(value["message_id"].as_str())
        .map(|(channel, message)| (discord::room_id(guild, channel), format!("d:{message}")));
    let person = &value["other_user"];
    let user = person["id"].as_str();
    let ours = |url: &&str| {
        url.starts_with("https://cdn.discordapp.com/")
            || url.starts_with("https://media.discordapp.net/")
    };
    let picture = value["icon_url"]
        .as_str()
        .filter(ours)
        .map(str::to_owned)
        .or_else(|| {
            let hash = person["avatar"].as_str()?;
            Some(backcord_discord::ready::avatar(user?, Some(hash)))
        });
    Some(ForYou {
        id: id.to_owned(),
        kind: value["type"].as_str().unwrap_or_default().to_owned(),
        said: value["message_content"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        read: value["acked"].as_bool().unwrap_or_default(),
        user: user.map(str::to_owned),
        name: person["global_name"]
            .as_str()
            .or_else(|| person["username"].as_str())
            .unwrap_or(&body)
            .to_owned(),
        picture,
        message,
        link: value["deeplink"]
            .as_str()
            .filter(|link| link.starts_with("https://discord.com/"))
            .map(str::to_owned),
        at: backcord_discord::message::snowflake_ms(id),
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::read;
    use crate::chat::ForYouPlace;

    #[test]
    fn an_item_says_what_it_is_and_where_it_goes() {
        let item = |kind: &str, more: serde_json::Value| {
            let mut value = serde_json::json!({
                "id": "1400000000000000009", "type": kind, "acked": false,
                "body": "**Carol** did something",
            });
            for (key, field) in more.as_object().into_iter().flatten() {
                value[key] = field.clone();
            }
            read(&value).expect("an item")
        };
        let carol = serde_json::json!({"other_user": {"id": "3", "username": "carol"}});
        let request = item("friend_request_pending", carol.clone());
        assert_eq!(request.body, "Carol did something");
        assert_eq!(request.name, "carol");
        assert_eq!(request.place(), Some(ForYouPlace::Requests));
        let accepted = item("friend_request_accepted", carol);
        assert_eq!(accepted.place(), Some(ForYouPlace::Person("3".into())));
        let reaction = item(
            "reaction_sent",
            serde_json::json!({
                "guild_id": "10", "message_channel_id": "21", "message_id": "7",
                "icon_url": "https://elsewhere.example/a.png",
            }),
        );
        assert_eq!(
            reaction.place(),
            Some(ForYouPlace::Message {
                room: "discord:10:21".into(),
                item: "d:7".into()
            })
        );
        assert!(reaction.picture.is_none(), "only Discord's own pictures");
        let stranger = item(
            "trending_content",
            serde_json::json!({"deeplink": "https://elsewhere.example/"}),
        );
        assert_eq!(stranger.place(), None, "only Discord's own links");
        assert!(read(&serde_json::json!({"id": "1", "body": " "})).is_none());
        assert!(read(&serde_json::json!({"body": "x"})).is_none());
    }
}
