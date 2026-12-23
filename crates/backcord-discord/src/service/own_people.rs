//! What this account keeps about itself and is offered: its last avatars,
//! the lists of games on its profile's board, and the people Discord
//! suggests as friends. See https://docs.discord.food (List Recent Avatars,
//! Modify Profile Widgets, List Friend Suggestions) and
//! docs/discord/people.md.

use anyhow::{Result, anyhow};
use serde_json::Value;

use super::Discord;
use crate::{ready, widgets};

/// One of this account's last avatars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentAvatar {
    pub id: String,
    /// The address of its picture.
    pub picture: String,
    /// It moves, which takes Nitro to wear.
    pub animated: bool,
    /// What Discord's client noted as it was uploaded: its file and when.
    pub description: String,
}

/// Someone Discord suggests as a friend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendSuggestion {
    pub user_id: String,
    /// Their display name, else their username.
    pub name: String,
    pub username: String,
    pub avatar: String,
    /// How many friends this account shares with them, when Discord says.
    pub mutual_friends: u64,
    /// The name they go by on the service they were found through.
    pub known_as: Option<String>,
}

/// The avatars in an answer from `GET /users/@me/avatars`, of the account
/// `me`.
fn parse_avatars(answer: &Value, me: &str) -> Vec<RecentAvatar> {
    answer["avatars"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|avatar| {
            let hash = avatar["storage_hash"].as_str()?;
            Some(RecentAvatar {
                id: avatar["id"].as_str()?.to_owned(),
                picture: ready::avatar(me, Some(hash)),
                animated: hash.starts_with("a_"),
                description: avatar["description"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect()
}

/// The people in an answer from `GET /friend-suggestions`.
fn parse_suggestions(answer: &Value) -> Vec<FriendSuggestion> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_suggestion)
        .collect()
}

/// A friend suggestion, as that answer and FRIEND_SUGGESTION_CREATE have it.
pub(super) fn parse_suggestion(suggestion: &Value) -> Option<FriendSuggestion> {
    let user = &suggestion["suggested_user"];
    let id = user["id"].as_str()?;
    let username = user["username"].as_str()?;
    let known_as = suggestion["contact_names"][0]
        .as_str()
        .or_else(|| suggestion["reasons"][0]["name"].as_str())
        .map(str::trim)
        .filter(|name| !name.is_empty());
    Some(FriendSuggestion {
        user_id: id.to_owned(),
        name: ready::display_name(user).unwrap_or(username).to_owned(),
        username: username.to_owned(),
        avatar: ready::avatar(id, user["avatar"].as_str()),
        mutual_friends: suggestion["mutual_friends_count"].as_u64().unwrap_or(0),
        known_as: known_as.map(str::to_owned),
    })
}

impl Discord {
    fn own_id(&self) -> Result<String> {
        let me = self.snapshots.borrow().user_id.clone();
        me.ok_or_else(|| anyhow!("Discord hasn't said who this account is yet"))
    }

    /// This account's last avatars, the newest first.
    pub async fn recent_avatars(&self) -> Result<Vec<RecentAvatar>> {
        let me = self.own_id()?;
        Ok(parse_avatars(&self.api.recent_avatars().await?, &me))
    }

    /// Takes one of the last avatars off the list.
    pub async fn delete_recent_avatar(&self, id: &str) -> Result<()> {
        self.api.delete_recent_avatar(id).await
    }

    /// Changes the game `lists` on this account's board. Discord takes the
    /// whole board at once, so it's read first, and what isn't in `lists`
    /// goes back as it was: other widgets, and a game's tags.
    pub async fn save_board(&self, lists: &[widgets::ListEdit]) -> Result<()> {
        let me = self.own_id()?;
        let profile = self.api.profile(&me, None).await?;
        let saved = self
            .api
            .set_widgets(&widgets::edited(&profile, lists)?)
            .await;
        self.forget_own_profile(None);
        saved
    }

    /// The games to offer for the board: those whose names match `query`,
    /// or with none those Discord suggests, at most
    /// [`widgets::GAMES_AT_ONCE`], with their pictures.
    pub async fn board_games(&self, query: &str) -> Result<Vec<widgets::Game>> {
        let query = query.trim();
        let (ids, mut found) = if query.is_empty() {
            let answer = self.api.suggested_games().await?;
            let mut ids: Vec<String> = Vec::new();
            for id in ["suggested_games", "suggested_wishlist_games"]
                .into_iter()
                .flat_map(|list| answer[list].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
            {
                if ids.len() < widgets::GAMES_AT_ONCE && !ids.iter().any(|known| known == id) {
                    ids.push(id.to_owned());
                }
            }
            (ids, Vec::new())
        } else {
            let mut found = widgets::parse_found(&self.api.games_autocomplete(query).await?);
            found.truncate(widgets::GAMES_AT_ONCE);
            (found.iter().map(|game| game.id.clone()).collect(), found)
        };
        if ids.is_empty() {
            return Ok(found);
        }
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        match self.api.games(&ids).await {
            // In the order they were offered, a search's without a game
            // object by what the search said.
            Ok(answer) => {
                let mut whole = widgets::parse_games(&answer);
                let games = ids.iter().filter_map(|id| {
                    whole
                        .iter()
                        .position(|game| game.id == *id)
                        .map(|at| whole.swap_remove(at))
                        .or_else(|| {
                            found
                                .iter()
                                .position(|game| game.id == *id)
                                .map(|at| found.swap_remove(at))
                        })
                });
                Ok(games.collect())
            }
            Err(error) if found.is_empty() => Err(error),
            Err(error) => {
                tracing::debug!(%error, "could not get the pictures of games found");
                Ok(found)
            }
        }
    }

    /// The people Discord suggests as friends.
    pub async fn friend_suggestions(&self) -> Result<Vec<FriendSuggestion>> {
        Ok(parse_suggestions(&self.api.friend_suggestions().await?))
    }

    /// Sends someone suggested a friend request. The lists change when
    /// Discord confirms it.
    pub async fn add_suggested_friend(&self, user: &str) -> Result<()> {
        self.api.add_suggested_friend(user).await
    }

    /// Takes someone off the friend suggestions.
    pub async fn dismiss_friend_suggestion(&self, user: &str) -> Result<()> {
        self.api.dismiss_friend_suggestion(user).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_the_last_avatars() {
        let avatars = parse_avatars(
            &json!({"avatars": [
                {"id": "7", "storage_hash": "abc", "description": "cat.png, added today"},
                {"id": "8", "storage_hash": "a_def", "description": null},
                {"id": "9"},
            ]}),
            "1",
        );
        assert_eq!(avatars.len(), 2);
        assert_eq!(avatars[0].id, "7");
        assert!(avatars[0].picture.contains("/avatars/1/abc.webp"));
        assert_eq!(avatars[0].description, "cat.png, added today");
        assert!(!avatars[0].animated && avatars[1].animated);
        assert!(parse_avatars(&json!({}), "1").is_empty());
    }

    #[test]
    fn reads_the_friend_suggestions() {
        let suggestions = parse_suggestions(&json!([
            {
                "suggested_user": {"id": "5", "username": "alien", "global_name": "Alien", "avatar": null},
                "reasons": [{"type": 1, "platform_type": "contacts", "name": "Gnarpy"}],
                "mutual_friends_count": 3
            },
            {"suggested_user": {"id": "6", "username": "bee", "global_name": null, "avatar": "b"}, "reasons": []},
            {"reasons": []},
        ]));
        assert_eq!(suggestions.len(), 2);
        let first = &suggestions[0];
        assert_eq!(
            (
                first.name.as_str(),
                first.username.as_str(),
                first.mutual_friends
            ),
            ("Alien", "alien", 3)
        );
        assert_eq!(first.known_as.as_deref(), Some("Gnarpy"));
        assert_eq!(suggestions[1].name, "bee");
        assert_eq!(suggestions[1].known_as, None);
    }
}
