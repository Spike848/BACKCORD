//! What this account keeps about itself and is offered, asked of Discord:
//! its last avatars, the games to put on its board, and the people Discord
//! suggests as friends. See docs/discord/people.md.

use super::{commands::NOT_DISCORD, *};
use crate::chat::{BoardChange, FriendSuggestion, ProfileGame, RecentAvatar, RecentAvatars};

/// A board's changes as the service takes them.
pub(super) fn board_lists(changes: &[BoardChange]) -> Vec<backcord_discord::widgets::ListEdit> {
    changes
        .iter()
        .map(|change| backcord_discord::widgets::ListEdit {
            kind: change.list.kind(),
            games: change
                .games
                .iter()
                .map(|game| backcord_discord::widgets::ListedGame {
                    id: game.id.clone(),
                    comment: game.comment.clone(),
                    tags: game.tags.clone(),
                })
                .collect(),
        })
        .collect()
}

/// Someone suggested, as the window takes them.
pub(super) fn suggestion(
    person: backcord_discord::service::own_people::FriendSuggestion,
) -> FriendSuggestion {
    FriendSuggestion {
        id: person.user_id,
        name: person.name,
        username: person.username,
        avatar: person.avatar,
        mutual_friends: person.mutual_friends,
        known_as: person.known_as,
    }
}

/// Why Discord refused, in the log whole and for the window in short.
fn why(what: &str, error: &anyhow::Error) -> String {
    tracing::warn!(error = format!("{error:#}"), "{what}");
    error.to_string()
}

/// Carries out one of these commands, or gives back any other.
pub(super) fn command(
    command: DiscordCommand,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let discord = discord.cloned().map_err(|_| NOT_DISCORD.to_owned());
    let events = events.clone();
    match command {
        DiscordCommand::RecentAvatars => {
            tokio::spawn(async move {
                let found = match discord {
                    Ok(discord) => discord
                        .recent_avatars()
                        .await
                        .map_err(|error| why("could not fetch the last avatars", &error)),
                    Err(error) => Err(error),
                };
                let _ = events.send(Event::RecentAvatars(match found {
                    Ok(avatars) => RecentAvatars::Loaded(
                        avatars
                            .into_iter()
                            .map(|avatar| RecentAvatar {
                                id: avatar.id,
                                picture: avatar.picture,
                                animated: avatar.animated,
                                description: avatar.description,
                            })
                            .collect(),
                    ),
                    Err(error) => RecentAvatars::Failed(error),
                }));
            });
        }
        DiscordCommand::DeleteRecentAvatar { id } => {
            tokio::spawn(async move {
                let result = match discord {
                    Ok(discord) => discord
                        .delete_recent_avatar(&id)
                        .await
                        .map_err(|error| why("could not delete a last avatar", &error)),
                    Err(error) => Err(error),
                };
                let _ = events.send(Event::RecentAvatarDeleted { id, result });
            });
        }
        DiscordCommand::BoardGames { query } => {
            tokio::spawn(async move {
                let found = match discord {
                    Ok(discord) => discord
                        .board_games(&query)
                        .await
                        .map_err(|error| why("could not find games for the board", &error)),
                    Err(error) => Err(error),
                };
                let games = found.map(|games| {
                    games
                        .into_iter()
                        .map(|game| ProfileGame {
                            id: game.id,
                            name: game.name,
                            icon: game.icon,
                            cover: game.cover,
                            comment: None,
                            tags: Vec::new(),
                        })
                        .collect()
                });
                let _ = events.send(Event::BoardGames { query, games });
            });
        }
        DiscordCommand::FriendSuggestions => {
            tokio::spawn(async move {
                let found = match discord {
                    Ok(discord) => discord
                        .friend_suggestions()
                        .await
                        .map_err(|error| why("could not fetch the friend suggestions", &error)),
                    Err(error) => Err(error),
                };
                let _ = events.send(Event::FriendSuggestions(
                    found.map(|people| people.into_iter().map(suggestion).collect()),
                ));
            });
        }
        DiscordCommand::AnswerSuggestion { user, add } => {
            tokio::spawn(async move {
                let result = match discord {
                    Ok(discord) if add => discord.add_suggested_friend(&user).await,
                    Ok(discord) => discord.dismiss_friend_suggestion(&user).await,
                    Err(error) => Err(anyhow::anyhow!(error)),
                }
                .map_err(|error| why("could not answer a friend suggestion", &error));
                let _ = events.send(Event::SuggestionAnswered { user, add, result });
            });
        }
        other => return Some(Command::Discord(other)),
    }
    None
}
