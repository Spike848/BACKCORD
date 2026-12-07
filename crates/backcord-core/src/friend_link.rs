//! Friend links: Discord's friend invites (`type` 2), a link anyone opens
//! to become this account's friend. Add Friend makes one, copies it and
//! revokes them, and takes one pasted in place of a username. Asked on the
//! Activities' runtime and API (`activity_host`), off the UI thread.

use serde_json::{Value, json};

use crate::activity_host::{api, on_runtime};

/// A friend link made: its address, and until when it works and how many
/// more times, as Discord says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub expires: Option<String>,
    pub uses_left: Option<u64>,
}

impl Link {
    fn of(invite: &Value) -> Option<Self> {
        let code = invite["code"].as_str()?;
        let uses_left = invite["max_uses"]
            .as_u64()
            .filter(|most| *most > 0)
            .map(|most| most.saturating_sub(invite["uses"].as_u64().unwrap_or(0)));
        Some(Self {
            url: format!("https://discord.gg/{code}"),
            expires: invite["expires_at"].as_str().map(str::to_owned),
            uses_left,
        })
    }
}

/// The friend link this account has, else a new one.
pub async fn make() -> Result<Link, String> {
    on_runtime(async {
        let api = api()?;
        let kept = api.friend_invites().await.unwrap_or(Value::Null);
        if let Some(link) = kept
            .as_array()
            .into_iter()
            .flatten()
            .filter(|invite| invite["type"].as_u64() == Some(2))
            .find_map(Link::of)
        {
            return Ok(link);
        }
        let made = api
            .create_friend_invite()
            .await
            .map_err(|error| error.to_string())?;
        Link::of(&made).ok_or_else(|| "Discord didn't give a link.".to_owned())
    })
    .await
}

/// Revokes this account's friend links: those sent stop working.
pub async fn revoke() -> Result<(), String> {
    on_runtime(async {
        api()?
            .revoke_friend_invites()
            .await
            .map_err(|error| error.to_string())
    })
    .await
}

/// The invite code in what was typed, when it's a Discord invite link
/// (`discord.gg/…`, `discord.com/invite/…`).
pub fn code_in(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let rest = typed
        .strip_prefix("https://")
        .or_else(|| typed.strip_prefix("http://"))
        .unwrap_or(typed);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let code = [
        "discord.gg/",
        "discord.com/invite/",
        "discordapp.com/invite/",
    ]
    .iter()
    .find_map(|prefix| rest.strip_prefix(prefix))?;
    let code = code.split(['?', '#', '/']).next().unwrap_or_default();
    (!code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| code.to_owned())
}

/// Accepts a friend link by its code: the name of who's now a friend.
/// A server's invite is refused here: Add Friend adds friends.
pub async fn accept(code: String) -> Result<String, String> {
    on_runtime(async move {
        let api = api()?;
        let invite = api
            .resolve_invite(&code, None)
            .await
            .map_err(|error| error.to_string())?;
        if invite["type"].as_u64() != Some(2) {
            return Err("That's a server's invite, not a friend link.".to_owned());
        }
        let inviter = &invite["inviter"];
        let name = inviter["global_name"]
            .as_str()
            .or_else(|| inviter["username"].as_str())
            .unwrap_or("them")
            .to_owned();
        let session = backcord_discord::activity::gateway_session().unwrap_or_default();
        api.accept_invite(&code, &session, &json!({"location": "Add Friend"}), None)
            .await
            .map_err(|error| error.to_string())?;
        Ok(name)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_code_in_a_link() {
        assert_eq!(
            code_in("https://discord.gg/AbC123").as_deref(),
            Some("AbC123")
        );
        assert_eq!(
            code_in("discord.com/invite/xyz?x=1").as_deref(),
            Some("xyz")
        );
        assert_eq!(code_in("someone"), None);
        assert_eq!(code_in("https://discord.gg/"), None);
    }

    #[test]
    fn reads_a_link_and_its_uses() {
        let link = Link::of(&json!({"code": "c", "max_uses": 5, "uses": 2, "expires_at": "2026-12-13T00:00:00+00:00"})).unwrap();
        assert_eq!(link.url, "https://discord.gg/c");
        assert_eq!(link.uses_left, Some(3));
    }
}
