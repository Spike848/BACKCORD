//! The account's connections and the applications it authorized, as
//! Discord's Connections and Authorized Apps settings show them. Connections
//! are the accounts on other services linked to it (`GET
//! /users/@me/connections`), each shown on the profile or not, its details,
//! the activity it brings and its friends synced as chosen (`PATCH
//! /users/@me/connections/{type}/{id}`), and unlinked (`DELETE`). A new one
//! starts on the service's page, whose address `GET
//! /connections/{type}/authorize` gives, for some with the account's
//! `handle`; a domain is linked once it shows a proof (`POST
//! /users/@me/connections/domain/{domain}`). Authorized apps are the OAuth2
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
    /// The servers of creators the account supports there, which the
    /// connection lets it join.
    pub servers: Vec<Server>,
}

/// A server a connection lets the account join (its `integrations`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    /// The integration's id, which joining takes.
    pub id: String,
    /// The server's id.
    pub guild: String,
    pub name: String,
    /// The address of the server's icon, if it has one.
    pub icon: Option<String>,
    /// The creator's name on the service.
    pub account: String,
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

/// The services a connection can be added for, by name. Each starts on its
/// own page, [`handle_example`]'s once it's known whose, except a domain.
/// Those Discord no longer adds (Instagram, Samsung, Skype) aren't among
/// them.
pub const SERVICES: [&str; 25] = [
    "amazon-music",
    "battlenet",
    "bluesky",
    "bungie",
    "crunchyroll",
    "domain",
    "ebay",
    "epicgames",
    "facebook",
    "github",
    "leagueoflegends",
    "letterboxd",
    "mastodon",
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

/// The services Connections shows at once, in Discord's own order; the
/// rest are behind View more.
pub const FIRST: [&str; 10] = [
    "twitch",
    "youtube",
    "battlenet",
    "steam",
    "reddit",
    "spotify",
    "xbox",
    "github",
    "playstation",
    "epicgames",
];

/// What a handle looks like on a service that has many servers, whose page
/// Discord gives only for a handle; none for a service with one page.
pub fn handle_example(kind: &str) -> Option<&'static str> {
    match kind {
        "bluesky" => Some("example.bsky.social"),
        "mastodon" => Some("@example@mastodon.social"),
        _ => None,
    }
}

/// The domain in what was typed, which may be a whole address; none when
/// it isn't one.
pub fn domain_of(typed: &str) -> Option<String> {
    let typed = typed.trim().to_lowercase();
    let host = typed
        .strip_prefix("https://")
        .or_else(|| typed.strip_prefix("http://"))
        .unwrap_or(&typed);
    let host = host.split(['/', '?', '#']).next().unwrap_or_default();
    let named = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|letter| letter.is_alphanumeric() || letter == '-')
    };
    (host.contains('.') && host.split('.').all(named)).then(|| host.to_owned())
}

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
        "letterboxd" => "Letterboxd",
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
        servers: found["integrations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server)
            .collect(),
    })
}

fn server(found: &Value) -> Option<Server> {
    let guild = &found["guild"];
    let id = guild["id"].as_str()?;
    Some(Server {
        id: found["id"].as_str()?.to_owned(),
        guild: id.to_owned(),
        name: guild["name"].as_str().unwrap_or_default().to_owned(),
        icon: guild["icon"]
            .as_str()
            .map(|icon| crate::ready::server_icon(id, icon)),
        account: found["account"]["name"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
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
    fn a_creators_servers_come_with_the_connection() {
        let answer = json!([{"type": "twitch", "id": "5", "name": "alice", "integrations": [
            {"id": "77", "type": "twitch", "account": {"id": "9", "name": "streamer"},
             "guild": {"id": "42", "name": "Streamer's", "icon": "abc"}},
            {"id": "78", "type": "twitch", "account": {"id": "8", "name": "gone"}},
        ]}]);
        let found = connections(&answer);
        assert_eq!(found[0].servers.len(), 1, "one without a server is none");
        let server = &found[0].servers[0];
        assert_eq!((server.id.as_str(), server.guild.as_str()), ("77", "42"));
        assert_eq!(server.account, "streamer");
        assert!(
            server
                .icon
                .as_deref()
                .is_some_and(|icon| icon.contains("/icons/42/abc"))
        );
    }

    #[test]
    fn a_domain_is_read_as_its_typed() {
        for (typed, domain) in [
            ("example.org", Some("example.org")),
            ("  HTTPS://Example.org/about?x=1 ", Some("example.org")),
            ("blog.example.co.uk", Some("blog.example.co.uk")),
            ("example", None),
            ("exa mple.org", None),
            ("example..org", None),
            (".org", None),
            ("", None),
        ] {
            assert_eq!(domain_of(typed).as_deref(), domain, "{typed:?}");
        }
    }

    #[test]
    fn every_service_first_shown_is_one_that_can_be_added() {
        assert!(FIRST.iter().all(|kind| SERVICES.contains(kind)));
        assert!(SERVICES.iter().all(|kind| service_name(kind) != *kind));
        assert!(handle_example("bluesky").is_some() && handle_example("mastodon").is_some());
        assert!(handle_example("twitch").is_none());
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
