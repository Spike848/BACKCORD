//! The account's connections and the applications it authorized, as
//! Discord's Connections and Authorized Apps settings show them. Connections
//! are the accounts on other services linked to it (`GET
//! /users/@me/connections`), each shown on the profile or not, its details,
//! the activity it brings and its friends synced as chosen (`PATCH
//! /users/@me/connections/{type}/{id}`), and unlinked (`DELETE`). A new one
//! starts on the service's page, whose address `GET
//! /connections/{type}/authorize` gives. Authorized apps are the OAuth2
//! authorizations (`GET /oauth2/tokens`), each with what it may do,
//! revoked with `DELETE /oauth2/tokens/{id}`. See
//! https://docs.discord.food/resources/connected-accounts and
//! https://docs.discord.food/topics/oauth2.

use serde_json::{Value, json};

/// A connection, as `GET /users/@me/connections` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    /// The service, as Discord names it: `steam`, `twitch`, `github`.
    pub kind: String,
    /// The account's id on that service.
    pub id: String,
    pub name: String,
    pub verified: bool,
    /// The service took back Discord's access: it needs connecting again.
    pub revoked: bool,
    /// `visibility` 1: the profile shows it.
    pub visible: bool,
    /// Details from the service (followers, games) shown on the profile,
    /// for a connection that has any; none otherwise.
    pub metadata_visible: Option<bool>,
    pub show_activity: bool,
    pub friend_sync: bool,
}

/// One of a connection's choices, as `PATCH` names its field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Visible,
    MetadataVisible,
    ShowActivity,
    FriendSync,
}

impl Setting {
    /// The body that turns it on or off.
    pub fn body(self, on: bool) -> Value {
        match self {
            Setting::Visible => json!({"visibility": u8::from(on)}),
            Setting::MetadataVisible => json!({"metadata_visibility": u8::from(on)}),
            Setting::ShowActivity => json!({"show_activity": on}),
            Setting::FriendSync => json!({"friend_sync": on}),
        }
    }
}

/// An application the account authorized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authorization {
    /// The authorization's id, which revoking it takes; a snowflake, so
    /// when it was made too.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The address of the application's icon, if it has one.
    pub icon: Option<String>,
    /// The scopes granted, such as `identify` and `guilds`.
    pub scopes: Vec<String>,
}

/// The services a connection can be added for, in the order Discord's
/// client lists them, that start on the service's own page. Domains (a DNS
/// record checked) and the services Discord no longer adds (Instagram,
/// Samsung, Skype) aren't among them.
pub const SERVICES: [&str; 22] = [
    "amazon-music",
    "battlenet",
    "bluesky",
    "bungie",
    "crunchyroll",
    "ebay",
    "epicgames",
    "facebook",
    "github",
    "leagueoflegends",
    "paypal",
    "playstation",
    "reddit",
    "riotgames",
    "roblox",
    "spotify",
    "steam",
    "tiktok",
    "twitch",
    "twitter",
    "xbox",
    "youtube",
];

/// A service's name as Discord's client writes it; the type itself for
/// one it doesn't know.
pub fn service_name(kind: &str) -> &str {
    match kind {
        "amazon-music" | "amazonmusic" => "Amazon Music",
        "battlenet" => "Battle.net",
        "bluesky" => "Bluesky",
        "bungie" => "Bungie.net",
        "contacts" => "Contacts",
        "crunchyroll" => "Crunchyroll",
        "domain" => "Domain",
        "ebay" => "eBay",
        "epicgames" => "Epic Games",
        "facebook" => "Facebook",
        "github" => "GitHub",
        "instagram" => "Instagram",
        "leagueoflegends" => "League of Legends",
        "mastodon" => "Mastodon",
        "paypal" => "PayPal",
        "playstation" | "playstation-stg" => "PlayStation Network",
        "reddit" => "Reddit",
        "riotgames" => "Riot Games",
        "roblox" => "Roblox",
        "samsung" => "Samsung Galaxy",
        "skype" => "Skype",
        "soundcloud" => "SoundCloud",
        "spotify" => "Spotify",
        "steam" => "Steam",
        "tiktok" => "TikTok",
        "twitch" => "Twitch",
        "twitter" => "X",
        "xbox" => "Xbox",
        "youtube" => "YouTube",
        other => other,
    }
}

/// Whether a service's activity can show as the account's status, which
/// Discord's client offers for these.
pub fn shows_activity(kind: &str) -> bool {
    matches!(
        kind,
        "amazon-music"
            | "battlenet"
            | "crunchyroll"
            | "leagueoflegends"
            | "playstation"
            | "riotgames"
            | "spotify"
            | "steam"
            | "twitch"
            | "xbox"
            | "youtube"
    )
}

/// Whether a service's friends can be synced to Discord.
pub fn syncs_friends(kind: &str) -> bool {
    matches!(kind, "battlenet" | "steam")
}

/// The connections in `GET /users/@me/connections`'s answer, or a
/// `PATCH`'s one; Contact Sync, which isn't a service, left out.
pub fn connections(answer: &Value) -> Vec<Connection> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(connection)
        .collect()
}

pub fn connection(found: &Value) -> Option<Connection> {
    let kind = found["type"].as_str().filter(|kind| *kind != "contacts")?;
    let has_details = found["metadata"]
        .as_object()
        .is_some_and(|details| !details.is_empty());
    Some(Connection {
        kind: kind.to_owned(),
        id: found["id"].as_str()?.to_owned(),
        name: found["name"].as_str().unwrap_or_default().to_owned(),
        verified: found["verified"].as_bool().unwrap_or(false),
        revoked: found["revoked"].as_bool().unwrap_or(false),
        visible: found["visibility"].as_u64() == Some(1),
        metadata_visible: has_details.then(|| found["metadata_visibility"].as_u64() == Some(1)),
        show_activity: found["show_activity"].as_bool().unwrap_or(false),
        friend_sync: found["friend_sync"].as_bool().unwrap_or(false),
    })
}

/// The authorizations in `GET /oauth2/tokens`'s answer.
pub fn authorizations(answer: &Value) -> Vec<Authorization> {
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|found| {
            let app = &found["application"];
            let app_id = text(&app["id"]);
            Some(Authorization {
                id: text(&found["id"])?,
                name: text(&app["name"]).unwrap_or_default(),
                description: text(&app["description"]),
                icon: app_id.zip(text(&app["icon"])).map(|(id, icon)| {
                    format!("{}/app-icons/{id}/{icon}.png?size=128", crate::ready::cdn())
                }),
                scopes: found["scopes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(text)
                    .collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_connection_and_its_choices() {
        let answer = json!([
            {"type": "steam", "id": "7656", "name": "alice", "verified": true,
             "visibility": 1, "metadata": {"game_count": "12"}, "metadata_visibility": 0,
             "show_activity": true, "friend_sync": false, "revoked": false},
            {"type": "github", "id": "9", "name": "alice-gh", "verified": true,
             "visibility": 0, "revoked": true},
            {"type": "contacts", "id": "c", "name": "Contacts"},
        ]);
        let found = connections(&answer);
        assert_eq!(found.len(), 2, "Contact Sync left out");
        assert!(found[0].visible && found[0].show_activity);
        assert_eq!(found[0].metadata_visible, Some(false));
        assert_eq!(found[1].metadata_visible, None, "no details to show");
        assert!(found[1].revoked && !found[1].visible);
        assert_eq!(service_name("playstation"), "PlayStation Network");
        assert_eq!(Setting::Visible.body(false), json!({"visibility": 0}));
    }

    #[test]
    fn reads_each_authorization_with_its_icon() {
        let answer = json!([
            {"id": "1", "scopes": ["identify", "guilds"],
             "application": {"id": "42", "name": "Bot", "icon": "abc", "description": ""}},
            {"scopes": ["identify"], "application": {"id": "43", "name": "No id"}},
        ]);
        let found = authorizations(&answer);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].scopes, ["identify", "guilds"]);
        assert_eq!(found[0].description, None);
        assert!(
            found[0]
                .icon
                .as_deref()
                .is_some_and(|icon| icon.ends_with("/app-icons/42/abc.png?size=128"))
        );
    }
}
