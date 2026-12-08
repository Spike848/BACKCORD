//! The risky plug-ins' one-off jobs, each asked for by a click: Import
//! Tokens (Testcord 486), Identity (485) and Server Copier (484). They run
//! on the Activities' runtime and API (`activity_host`), off the UI thread,
//! one Discord request every [`GAP`] at most, and say how they went.

use base64::Engine as _;
use serde_json::{Value, json};

use crate::activity_host::{api, on_runtime};
use backcord_discord::{api::Api, token};

/// The least time between two of their requests.
const GAP: std::time::Duration = std::time::Duration::from_secs(3);
/// The most emoji Server Copier copies: those a server without boosts has.
const MOST_EMOJI: usize = 50;
/// The most tokens one import takes.
const MOST_TOKENS: usize = 20;

/// The tokens in `text`: apart by spaces, lines, commas or semicolons.
pub fn tokens_in(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter_map(|token| token::clean(token).ok())
        .take(MOST_TOKENS)
        .collect()
}

/// Import Tokens: checks each token with Discord and keeps those it
/// accepts as saved accounts, to switch to from Switch Accounts.
pub async fn import_tokens(text: String) -> Result<String, String> {
    let tokens = tokens_in(&text);
    if tokens.is_empty() {
        return Err("No token to import.".into());
    }
    on_runtime(async move {
        let (mut kept, mut refused) = (Vec::new(), 0usize);
        for (at, token) in tokens.iter().enumerate() {
            if at > 0 {
                tokio::time::sleep(GAP).await;
            }
            let checked = async {
                let api = Api::new(token.clone())?;
                let me = api.me().await?;
                let account = token::Saved {
                    name: me.global_name.clone().unwrap_or(me.username.clone()),
                    id: me.id,
                    avatar: None,
                };
                token::keep_saved(&account, token)?;
                anyhow::Ok(account.name)
            };
            match checked.await {
                Ok(name) => kept.push(name),
                Err(error) => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "Import Tokens: a token was refused"
                    );
                    refused += 1;
                }
            }
        }
        Ok(if refused == 0 {
            format!("Imported: {}.", kept.join(", "))
        } else {
            format!(
                "Imported: {}. Refused by Discord: {refused}.",
                if kept.is_empty() {
                    "none".to_owned()
                } else {
                    kept.join(", ")
                }
            )
        })
    })
    .await
}

const FIRST: [&str; 16] = [
    "Nova", "Ash", "Luna", "Kai", "Mira", "Rook", "Sage", "Echo", "Vex", "Iris", "Juno", "Onyx",
    "Pixel", "Raven", "Zed", "Wren",
];
const SECOND: [&str; 16] = [
    "Fox", "Storm", "Byte", "Moon", "Frost", "Blaze", "Shade", "Drift", "Spark", "Vale", "Cloud",
    "Ember", "Rift", "Wolf", "Glitch", "Bloom",
];
const BIOS: [&str; 8] = [
    "just vibing",
    "probably asleep",
    "coffee first",
    "lost in the music",
    "night owl",
    "touch grass? never heard of it",
    "here for the memes",
    "brb, saving the world",
];
const PRONOUNS: [&str; 4] = ["they/them", "he/him", "she/her", "any/all"];

/// A made-up persona: display name, bio and pronouns.
pub fn persona(pick: impl Fn(usize) -> usize) -> (String, String, String) {
    let name = format!("{}{}", FIRST[pick(FIRST.len())], SECOND[pick(SECOND.len())]);
    (
        name,
        BIOS[pick(BIOS.len())].to_owned(),
        PRONOUNS[pick(PRONOUNS.len())].to_owned(),
    )
}

/// Identity: this account's display name, bio and pronouns become a
/// made-up persona's.
pub async fn random_identity() -> Result<String, String> {
    on_runtime(async move {
        let api = api()?;
        let (name, bio, pronouns) = persona(|len| rand::random_range(0..len));
        api.modify_me(&json!({"global_name": name}))
            .await
            .map_err(|error| error.to_string())?;
        tokio::time::sleep(GAP).await;
        api.modify_profile_me(&json!({"bio": bio, "pronouns": pronouns}))
            .await
            .map_err(|error| error.to_string())?;
        Ok(format!("You're now {name}."))
    })
    .await
}

/// The channel types a new server takes, from a copied one's: news, stage
/// and forum channels need a Community server, so they become text and
/// voice channels.
fn copied_type(kind: u64) -> Option<u64> {
    match kind {
        0 | 5 | 15 => Some(0),
        2 | 13 => Some(2),
        4 => Some(4),
        _ => None,
    }
}

/// The body of `POST /guilds` for a copy of `guild` (its object, with its
/// roles) with `channels`: roles and channels by stand-in ids, each
/// channel with its roles' overwrites. Members' own overwrites are left
/// out: nobody else is in the copy.
pub fn copy_body(guild: &Value, channels: &Value, icon: Option<String>) -> Value {
    let id = guild["id"].as_str().unwrap_or_default();
    let mut roles: Vec<&Value> = guild["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|role| role["managed"] != true)
        .collect();
    // @everyone first, then the others from the lowest.
    roles.sort_by_key(|role| {
        (
            role["id"].as_str() != Some(id),
            role["position"].as_i64().unwrap_or(0),
        )
    });
    let role_ids: Vec<&str> = roles
        .iter()
        .filter_map(|role| role["id"].as_str())
        .collect();
    let role_of = |known: &str| role_ids.iter().position(|role| *role == known);
    let roles: Vec<Value> = roles
        .iter()
        .enumerate()
        .map(|(at, role)| {
            json!({
                "id": at,
                "name": role["name"],
                "color": role["color"],
                "hoist": role["hoist"],
                "mentionable": role["mentionable"],
                "permissions": role["permissions"],
            })
        })
        .collect();
    let mut listed: Vec<&Value> = channels
        .as_array()
        .into_iter()
        .flatten()
        .filter(|channel| channel["type"].as_u64().and_then(copied_type).is_some())
        .collect();
    // Categories first, so their channels find them.
    listed.sort_by_key(|channel| {
        (
            channel["type"].as_u64() != Some(4),
            channel["position"].as_i64().unwrap_or(0),
        )
    });
    let channel_ids: Vec<&str> = listed
        .iter()
        .filter_map(|channel| channel["id"].as_str())
        .collect();
    let stand_in = |known: &str| {
        channel_ids
            .iter()
            .position(|channel| *channel == known)
            .map(|at| 1000 + at)
    };
    let channels: Vec<Value> = listed
        .iter()
        .map(|channel| {
            let overwrites: Vec<Value> = channel["permission_overwrites"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|overwrite| overwrite["type"].as_u64() == Some(0))
                .filter_map(|overwrite| {
                    let role = role_of(overwrite["id"].as_str()?)?;
                    Some(json!({"id": role, "type": 0, "allow": overwrite["allow"], "deny": overwrite["deny"]}))
                })
                .collect();
            let kind = channel["type"].as_u64().and_then(copied_type).unwrap_or(0);
            let mut copy = json!({
                "id": stand_in(channel["id"].as_str().unwrap_or_default()),
                "name": channel["name"],
                "type": kind,
                "permission_overwrites": overwrites,
            });
            if let Some(parent) = channel["parent_id"].as_str().and_then(stand_in) {
                copy["parent_id"] = parent.into();
            }
            for field in ["topic", "nsfw", "rate_limit_per_user", "user_limit"] {
                if !channel[field].is_null() {
                    copy[field] = channel[field].clone();
                }
            }
            if kind == 2 {
                // A boosted server's bitrate may be more than a new one allows.
                let bitrate = channel["bitrate"].as_u64().unwrap_or(64_000).min(96_000);
                copy["bitrate"] = bitrate.into();
            }
            copy
        })
        .collect();
    let name = guild["name"].as_str().unwrap_or("Server");
    json!({
        "name": format!("{name} (copy)").chars().take(100).collect::<String>(),
        "icon": icon,
        "roles": roles,
        "channels": channels,
        "system_channel_id": null,
    })
}

/// A picture of Discord's CDN as a data address, as Discord takes icons and
/// emoji.
async fn data_address(api: &Api, url: &str, kind: &str) -> Option<String> {
    let bytes = api.download(url, 2 * 1024 * 1024).await.ok()?;
    Some(format!(
        "data:image/{kind};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Server Copier: a new server of this account's with the channels,
/// categories, roles, permissions and emoji of `guild`.
pub async fn copy_server(guild: String) -> Result<String, String> {
    on_runtime(async move {
        let api = api()?;
        let source = api.guild(&guild).await.map_err(|error| error.to_string())?;
        tokio::time::sleep(GAP).await;
        let channels = api
            .guild_channels(&guild)
            .await
            .map_err(|error| error.to_string())?;
        let cdn = backcord_discord::ready::cdn();
        let icon = match source["icon"].as_str() {
            Some(hash) => {
                data_address(&api, &format!("{cdn}/icons/{guild}/{hash}.png"), "png").await
            }
            None => None,
        };
        tokio::time::sleep(GAP).await;
        let made = api
            .create_guild(&copy_body(&source, &channels, icon))
            .await
            .map_err(|error| error.to_string())?;
        let new = made["id"].as_str().unwrap_or_default().to_owned();
        let mut copied = 0;
        for emoji in source["emojis"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MOST_EMOJI)
        {
            let (Some(id), Some(name)) = (emoji["id"].as_str(), emoji["name"].as_str()) else {
                continue;
            };
            let kind = if emoji["animated"] == true {
                "gif"
            } else {
                "png"
            };
            tokio::time::sleep(GAP).await;
            let Some(image) = data_address(&api, &format!("{cdn}/emojis/{id}.{kind}"), kind).await
            else {
                continue;
            };
            tokio::time::sleep(GAP).await;
            match api.create_emoji(&new, name, &image).await {
                Ok(_) => copied += 1,
                Err(error) => {
                    tracing::warn!(%error, "Server Copier: an emoji wasn't copied");
                }
            }
        }
        let name = made["name"].as_str().unwrap_or("The copy");
        Ok(format!("{name} is ready, with {copied} emoji."))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_picked_out() {
        assert_eq!(
            tokens_in(" aaa.bbb.ccc ,\n\"ddd.eee\";  "),
            ["aaa.bbb.ccc", "ddd.eee"]
        );
        assert!(tokens_in(" , ; ").is_empty());
    }

    #[test]
    fn a_persona_is_made_of_the_lists() {
        let (name, bio, pronouns) = persona(|_| 0);
        assert_eq!(name, "NovaFox");
        assert_eq!(bio, BIOS[0]);
        assert_eq!(pronouns, PRONOUNS[0]);
    }

    #[test]
    fn a_copy_keeps_roles_channels_and_their_overwrites() {
        let guild = json!({
            "id": "1", "name": "Club",
            "roles": [
                {"id": "5", "name": "Mods", "position": 2, "permissions": "8", "color": 1, "hoist": true, "mentionable": false},
                {"id": "1", "name": "@everyone", "position": 0, "permissions": "1024"},
                {"id": "6", "name": "Bot", "position": 1, "managed": true},
            ],
        });
        let channels = json!([
            {"id": "20", "name": "chat", "type": 0, "position": 0, "parent_id": "10",
             "permission_overwrites": [
                {"id": "5", "type": 0, "allow": "1024", "deny": "0"},
                {"id": "99", "type": 1, "allow": "1024", "deny": "0"}]},
            {"id": "10", "name": "Text", "type": 4, "position": 0},
            {"id": "30", "name": "Voice", "type": 2, "position": 1, "bitrate": 384000},
            {"id": "40", "name": "thread", "type": 11},
        ]);
        let body = copy_body(&guild, &channels, None);
        assert_eq!(body["name"], "Club (copy)");
        let roles = body["roles"].as_array().unwrap();
        assert_eq!(roles.len(), 2, "the bot's role stays behind");
        assert_eq!(roles[0]["name"], "@everyone");
        assert_eq!(roles[1]["id"], 1);
        let channels = body["channels"].as_array().unwrap();
        assert_eq!(channels.len(), 3, "no thread");
        assert_eq!(channels[0]["name"], "Text");
        let chat = channels
            .iter()
            .find(|channel| channel["name"] == "chat")
            .unwrap();
        assert_eq!(chat["parent_id"], channels[0]["id"]);
        assert_eq!(
            chat["permission_overwrites"],
            json!([{"id": 1, "type": 0, "allow": "1024", "deny": "0"}])
        );
        let voice = channels
            .iter()
            .find(|channel| channel["name"] == "Voice")
            .unwrap();
        assert_eq!(voice["bitrate"], 96_000);
    }
}
