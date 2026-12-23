//! The widgets on someone's profile board, as `widgets` in their profile
//! gives them: `{id, data: {type, ...}}`, the game lists' `data` holding
//! `games: [{game_id, comment, tags}]`.

use anyhow::{Result, anyhow};
use serde_json::{Value, json};

use crate::ready;

/// What Discord's client calls a game it has no name for.
pub const UNKNOWN_GAME: &str = "Unknown game";
/// How many games Discord's client asks after at once.
pub const GAMES_AT_ONCE: usize = 20;

/// A widget on a board.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Widget {
    /// Its heading, as Discord's client gives its type.
    pub title: String,
    /// The application it shows, whose name is its heading.
    pub application: Option<String>,
    /// The games it lists, for a game list.
    pub games: Vec<WidgetGame>,
    /// It's a game list, rather than something else shown only in Discord.
    pub lists_games: bool,
}

/// A game on a widget.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WidgetGame {
    pub id: String,
    /// What they said about it, on a Favorite Game.
    pub comment: Option<String>,
    /// How they play it or feel about it, by Discord's names for the tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Its name, once [`name_games`] has it.
    pub name: String,
    /// The address of its picture, once [`name_games`] has it.
    pub icon: Option<String>,
    /// The address of its cover art, tall as a box, once [`name_games`] has it.
    #[serde(default)]
    pub cover: Option<String>,
}

/// A game as `GET /games` describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    pub id: String,
    pub name: String,
    /// The address of its icon, else of its cover.
    pub icon: Option<String>,
    /// The address of its cover art.
    pub cover: Option<String>,
}

/// A list of games as this account's board should hold it: the list's
/// `type`, and its games in order. An empty list goes from the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListEdit {
    pub kind: &'static str,
    pub games: Vec<ListedGame>,
}

/// A game on such a list: its id, what's said of it and its tags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedGame {
    pub id: String,
    pub comment: Option<String>,
    pub tags: Vec<String>,
}

/// The body that puts `lists` on the board `profile` has, for `PUT
/// /users/@me/widgets`, which replaces it whole: what `lists` doesn't name
/// stays as Discord gave it, and so does what else a game that stays has. A
/// whole profile without `widgets` has an empty board, but a cut-down one is
/// an error, as sending an empty board in its place would clear it.
pub fn edited(profile: &Value, lists: &[ListEdit]) -> Result<Value> {
    let mut widgets = match &profile["widgets"] {
        Value::Array(widgets) => widgets.clone(),
        Value::Null if profile["user_profile"].is_object() => Vec::new(),
        _ => return Err(anyhow!("Discord's answer had no board")),
    };
    for list in lists {
        let at = widgets
            .iter()
            .position(|widget| widget["data"]["type"].as_str() == Some(list.kind));
        if list.games.is_empty() {
            if let Some(at) = at {
                widgets.remove(at);
            }
            continue;
        }
        let had = at.map_or(Value::Null, |at| widgets[at]["data"]["games"].clone());
        let games: Vec<Value> = list
            .games
            .iter()
            .map(|listed| {
                let mut game = had
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|game| game["game_id"].as_str() == Some(listed.id.as_str()))
                    .cloned()
                    .unwrap_or_else(|| json!({ "game_id": listed.id }));
                if listed.comment.is_some() || game.get("comment").is_some() {
                    game["comment"] = json!(listed.comment);
                }
                if !listed.tags.is_empty() || game.get("tags").is_some() {
                    game["tags"] = json!(listed.tags);
                }
                game
            })
            .collect();
        match at {
            Some(at) => widgets[at]["data"]["games"] = games.into(),
            None => widgets.push(json!({"data": {"type": list.kind, "games": games}})),
        }
    }
    Ok(json!({ "widgets": widgets }))
}

/// The games in an answer from `GET /games/autocomplete`: `[{id, name,
/// icon}]`, the icon a hash.
pub fn parse_found(value: &Value) -> Vec<Game> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|game| {
            let id = game["id"].as_str()?;
            Some(Game {
                id: id.to_owned(),
                name: game["name"].as_str()?.to_owned(),
                icon: game["icon"]
                    .as_str()
                    .filter(|icon| !icon.is_empty())
                    .map(|icon| ready::application_icon(id, icon)),
                cover: None,
            })
        })
        .collect()
}

/// The widgets in a profile. Those of a type Discord's client doesn't know
/// are left out, as it leaves them out; a game listed twice shows once.
pub fn parse(value: &Value) -> Vec<Widget> {
    value["widgets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(widget)
        .collect()
}

fn widget(value: &Value) -> Option<Widget> {
    let data = &value["data"];
    let (title, lists_games) = match data["type"].as_str()? {
        "favorite_games" => ("Favorite Game", true),
        "current_games" => ("Games in Rotation", true),
        "want_to_play_games" => ("Want to Play", true),
        "played_games" => ("Games I Like", true),
        "application" => ("Application", false),
        "personal" => ("Personal", false),
        "clips_gallery" => ("Clips Gallery", false),
        _ => return None,
    };
    let mut seen = std::collections::HashSet::new();
    let games = data["games"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|game| {
            let id = game["game_id"].as_str()?;
            seen.insert(id).then(|| WidgetGame {
                id: id.to_owned(),
                comment: game["comment"]
                    .as_str()
                    .filter(|comment| !comment.trim().is_empty())
                    .map(str::to_owned),
                tags: game["tags"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|tag| tag.as_str().map(str::to_owned))
                    .collect(),
                name: UNKNOWN_GAME.to_owned(),
                icon: None,
                cover: None,
            })
        })
        .collect();
    Some(Widget {
        title: title.to_owned(),
        application: data["application_id"].as_str().map(str::to_owned),
        games,
        lists_games,
    })
}

/// The games in an answer from `GET /games?game_ids=...`.
pub fn parse_games(value: &Value) -> Vec<Game> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, game)| {
            let id = game["id"].as_str()?;
            let media = &game["media"];
            // How Discord gives a game's pictures, which the board's covers
            // are read from: the first game of each answer, for the log.
            if index == 0 {
                let mut said = media.to_string();
                said.truncate(said.floor_char_boundary(600));
                tracing::debug!(id, media = %said, "a game's pictures as Discord gives them");
            }
            Some(Game {
                id: id.to_owned(),
                name: game["name"].as_str().unwrap_or(UNKNOWN_GAME).to_owned(),
                icon: game_picture(id, &media["icon"])
                    .or_else(|| game_picture(id, &media["cover"])),
                cover: game_picture(id, &media["cover"]),
            })
        })
        .collect()
}

/// A game's picture, which Discord's client reads as `{type, value}`: the
/// hash of one on its CDN, or an address.
fn game_picture(id: &str, media: &Value) -> Option<String> {
    let value = media["value"].as_str().filter(|value| !value.is_empty())?;
    match media["type"].as_str()? {
        "hash" => Some(ready::application_icon(id, value)),
        "url" => Some(value.to_owned()),
        _ => None,
    }
}

/// Gives the widgets' games the names and pictures in `games`; one that isn't
/// there stays an unknown game, as in Discord's client.
pub fn name_games(widgets: &mut [Widget], games: &[Game]) {
    for game in widgets.iter_mut().flat_map(|widget| &mut widget.games) {
        if let Some(known) = games.iter().find(|known| known.id == game.id) {
            game.name.clone_from(&known.name);
            game.icon.clone_from(&known.icon);
            game.cover.clone_from(&known.cover);
        }
    }
}

/// Heads application widgets with the names in an answer from `GET
/// /applications/public`.
pub fn name_applications(widgets: &mut [Widget], applications: &Value) {
    for widget in widgets {
        let Some(id) = widget.application.as_deref() else {
            continue;
        };
        let name = applications
            .as_array()
            .into_iter()
            .flatten()
            .find(|application| application["id"].as_str() == Some(id))
            .and_then(|application| application["name"].as_str());
        if let Some(name) = name {
            widget.title = name.to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Changing one list leaves the rest of the board as Discord gave it.
    #[test]
    fn a_boards_lists_change_and_the_rest_stays() {
        let profile = json!({"widgets": [
            {"id": "1", "data": {"type": "application", "application_id": "20"}},
            {"id": "2", "data": {"type": "favorite_games", "games": [
                {"game_id": "10", "comment": "The best", "tags": ["expert"]},
            ]}},
            {"id": "3", "data": {"type": "played_games", "games": [{"game_id": "11"}]}},
        ]});
        let list = |kind, games: &[(&str, Option<&str>)]| ListEdit {
            kind,
            games: games
                .iter()
                .map(|(id, comment)| ListedGame {
                    id: (*id).to_owned(),
                    comment: comment.map(str::to_owned),
                    tags: if *id == "10" {
                        vec!["casual".into(), "love_it".into()]
                    } else {
                        Vec::new()
                    },
                })
                .collect(),
        };
        let body = edited(
            &profile,
            &[
                list("favorite_games", &[("10", Some("Still"))]),
                list("played_games", &[]),
                list("want_to_play_games", &[("12", None), ("13", None)]),
            ],
        )
        .unwrap();
        assert_eq!(
            body,
            json!({"widgets": [
                {"id": "1", "data": {"type": "application", "application_id": "20"}},
                {"id": "2", "data": {"type": "favorite_games", "games": [
                    {"game_id": "10", "comment": "Still", "tags": ["casual", "love_it"]},
                ]}},
                {"data": {"type": "want_to_play_games", "games": [
                    {"game_id": "12"}, {"game_id": "13"},
                ]}},
            ]})
        );
        assert_eq!(parse(&profile)[1].games[0].tags, ["expert"]);
        // A comment taken away is sent as none.
        let body = edited(&profile, &[list("favorite_games", &[("10", None)])]).unwrap();
        assert!(body["widgets"][1]["data"]["games"][0]["comment"].is_null());
        // No board in the answer isn't an empty board.
        assert!(edited(&json!({"user": {}}), &[]).is_err());
        assert!(edited(&json!({"user_profile": {}}), &[]).is_ok());
    }

    #[test]
    fn a_games_cover_is_kept_beside_its_icon() {
        let games = parse_games(&json!([
            {"id": "10", "name": "Doom", "media": {
                "icon": {"type": "url", "value": "https://example.com/icon.png"},
                "cover": {"type": "url", "value": "https://example.com/cover.png"},
            }},
            {"id": "11", "name": "Quake", "media": {}},
        ]));
        assert_eq!(
            games[0].icon.as_deref(),
            Some("https://example.com/icon.png")
        );
        assert_eq!(
            games[0].cover.as_deref(),
            Some("https://example.com/cover.png")
        );
        assert_eq!(games[1].cover, None);
        let mut widgets = parse(&json!({"widgets": [
            {"id": "w", "data": {"type": "played_games", "games": [{"game_id": "10"}]}},
        ]}));
        name_games(&mut widgets, &games);
        assert_eq!(
            widgets[0].games[0].cover.as_deref(),
            Some("https://example.com/cover.png")
        );
    }

    #[test]
    fn game_lists_are_read_as_the_client_reads_them() {
        let profile = json!({"widgets": [
            {"id": "w1", "data": {"type": "favorite_games", "games": [
                {"game_id": "10", "comment": "The best", "tags": ["rpg"]},
            ]}},
            {"id": "w2", "data": {"type": "current_games", "games": [
                {"game_id": "11", "comment": ""},
                {"game_id": "12"},
                {"game_id": "11"},
            ]}},
            {"id": "w3", "data": {"type": "want_to_play_games", "games": []}},
            {"id": "w4", "data": {"type": "played_games", "games": [{"game_id": "13"}]}},
        ]});
        let widgets = parse(&profile);
        let titles: Vec<_> = widgets.iter().map(|widget| widget.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Favorite Game",
                "Games in Rotation",
                "Want to Play",
                "Games I Like"
            ]
        );
        assert!(widgets.iter().all(|widget| widget.lists_games));
        assert_eq!(widgets[0].games[0].id, "10");
        assert_eq!(widgets[0].games[0].comment.as_deref(), Some("The best"));
        let rotation: Vec<_> = widgets[1].games.iter().map(|game| &game.id).collect();
        assert_eq!(rotation, ["11", "12"], "a game listed twice shows once");
        assert_eq!(widgets[1].games[0].comment, None);
        assert_eq!(widgets[0].games[0].name, "Unknown game");
    }

    #[test]
    fn other_widgets_keep_their_heading_and_unknown_ones_go() {
        let profile = json!({"widgets": [
            {"id": "a", "data": {"type": "application", "application_id": "20"}},
            {"id": "b", "data": {"type": "personal", "header": "Hi", "sections": []}},
            {"id": "c", "data": {"type": "clips_gallery", "clips": []}},
            {"id": "d", "data": {"type": "something_new"}},
            {"id": "e"},
        ]});
        let mut widgets = parse(&profile);
        let titles: Vec<_> = widgets.iter().map(|widget| widget.title.as_str()).collect();
        assert_eq!(titles, ["Application", "Personal", "Clips Gallery"]);
        assert!(widgets.iter().all(|widget| !widget.lists_games));
        name_applications(
            &mut widgets,
            &json!([{"id": "20", "name": "A Bot", "icon": "h"}]),
        );
        assert_eq!(widgets[0].title, "A Bot");
        assert_eq!(widgets[0].application.as_deref(), Some("20"));
        assert_eq!(parse(&json!({})), []);
        assert_eq!(parse(&json!({"widgets": null})), []);
    }

    #[test]
    fn games_get_their_names_and_pictures() {
        let games = parse_games(&json!([
            {"id": "10", "name": "Icon Game", "media": {
                "icon": {"type": "hash", "value": "ic"},
                "cover": {"type": "hash", "value": "co"},
            }},
            {"id": "11", "name": "Cover Game", "media": {
                "icon": {"type": "hash", "value": ""},
                "cover": {"type": "url", "value": "https://cdn.discordapp.com/x.png"},
            }},
            {"id": "12", "name": "Bare Game"},
            {"name": "No id"},
        ]));
        assert_eq!(games.len(), 3);
        assert!(
            games[0]
                .icon
                .as_deref()
                .unwrap()
                .contains("/app-icons/10/ic.webp")
        );
        assert_eq!(
            games[1].icon.as_deref(),
            Some("https://cdn.discordapp.com/x.png")
        );
        assert_eq!(games[2].icon, None);

        let mut widgets = parse(&json!({"widgets": [
            {"data": {"type": "played_games", "games": [{"game_id": "12"}, {"game_id": "99"}]}},
        ]}));
        name_games(&mut widgets, &games);
        assert_eq!(widgets[0].games[0].name, "Bare Game");
        assert_eq!(widgets[0].games[1].name, "Unknown game");
    }
}
