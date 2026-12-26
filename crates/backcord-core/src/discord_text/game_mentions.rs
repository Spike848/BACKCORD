//! Game Mentions (Plugins): searches Discord's games and fetches games by
//! id, for the chips of game mentions, the game search and the game's
//! profile.

use serde_json::Value;

use super::*;
use crate::chat::{GameAsk, GameInfo};

/// Asks Discord's games, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::Games(ask)) = command else {
        return Some(command);
    };
    let discord = match discord {
        Ok(discord) => discord.clone(),
        Err(error) => {
            let _ = events.send(Event::Games {
                ask,
                games: Err(error.to_owned()),
            });
            return None;
        }
    };
    let events = events.clone();
    tokio::spawn(async move {
        let answer = match &ask {
            GameAsk::Search(query) => discord.reply_extras_game_search(query).await,
            GameAsk::Named(ids) => {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                discord.game_mentions(&ids).await
            }
        };
        let games = answer
            .map(|answer| games(&answer))
            .map_err(|error| format!("{error:#}"));
        let _ = events.send(Event::Games { ask, games });
    });
    None
}

/// The games in an answer from `GET /games/autocomplete` or `GET
/// /games?game_ids=`: the game object's own fields first, then what its
/// `supplemental_game_data` adds.
pub fn games(answer: &Value) -> Vec<GameInfo> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|game| {
            let id = game["id"].as_str()?;
            let more = &game["supplemental_game_data"];
            let words = |value: &Value| value.as_str().unwrap_or_default().trim().to_owned();
            let summary = [
                &game["summary_localized"],
                &game["summary"],
                &game["description"],
                &more["summary"],
            ]
            .into_iter()
            .map(words)
            .find(|summary| !summary.is_empty())
            .unwrap_or_default();
            // A company's roles: 1 publishes, 2 develops.
            let companies = |role: u64, named: &Value| -> Vec<String> {
                let own: Vec<String> = game["companies"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|company| {
                        company["roles"]
                            .as_array()
                            .is_some_and(|roles| roles.iter().any(|is| is.as_u64() == Some(role)))
                    })
                    .map(|company| words(&company["name"]))
                    .filter(|name| !name.is_empty())
                    .collect();
                if !own.is_empty() {
                    return own;
                }
                named
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(words)
                    .filter(|name| !name.is_empty())
                    .collect()
            };
            let released = match &game["first_release_date"] {
                Value::String(date) => date.get(..10).map(str::to_owned),
                Value::Number(seconds) => seconds
                    .as_i64()
                    .map(|seconds| crate::clock::timestamp(seconds, 'D')),
                _ => None,
            };
            Some(GameInfo {
                id: id.to_owned(),
                name: words(&game["name"]),
                summary,
                publishers: companies(1, &more["publisher_names"]),
                developers: companies(2, &more["developer_names"]),
                released,
                links: game["websites"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|site| words(&site["url"]))
                    .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
                    .collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn games_are_read_from_a_search_and_from_their_objects() {
        let found = games(&json!([
            {"id": "7", "name": "Starfall Tactics", "icon": "c0ffee"},
            {"name": "no id"},
        ]));
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].id.as_str(), found[0].name.as_str()),
            ("7", "Starfall Tactics")
        );
        assert!(found[0].summary.is_empty() && found[0].links.is_empty());

        let named = games(&json!([{
            "id": "7",
            "name": "Starfall Tactics",
            "summary": "Fleets in space.",
            "companies": [
                {"name": "Orbit Games", "roles": [1, 2]},
                {"name": "Deep Works", "roles": [2]},
                {"name": "Porter", "roles": [3]},
            ],
            "first_release_date": "2019-04-02T00:00:00+00:00",
            "websites": [
                {"url": "https://starfall.example", "category": 1},
                {"url": "javascript:alert(1)", "category": 2},
            ],
            "supplemental_game_data": {"summary": "Other words.", "publisher_names": ["Nobody"]},
        }]));
        let game = &named[0];
        assert_eq!(game.summary, "Fleets in space.");
        assert_eq!(game.publishers, ["Orbit Games"]);
        assert_eq!(game.developers, ["Orbit Games", "Deep Works"]);
        assert_eq!(game.released.as_deref(), Some("2019-04-02"));
        assert_eq!(game.links, ["https://starfall.example"]);

        // What the game object leaves out, its supplemental data gives.
        let more = games(&json!([{
            "id": "8",
            "name": "Moss Garden",
            "supplemental_game_data": {
                "summary": "A quiet garden.",
                "publisher_names": ["Fern"],
                "developer_names": ["Lichen"],
            },
        }]));
        assert_eq!(more[0].summary, "A quiet garden.");
        assert_eq!(more[0].publishers, ["Fern"]);
        assert_eq!(more[0].developers, ["Lichen"]);
        assert!(games(&json!({"message": "no"})).is_empty());
    }
}
