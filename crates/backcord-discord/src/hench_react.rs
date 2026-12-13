//! Summon Henchmen's "react with all": a henchman, one of the person's
//! other saved accounts, adds or takes back every reaction a message has,
//! with its own login. It first asks for the channel: an account that
//! can't see it (not in the server, not in the group) does nothing. A
//! custom emoji it can't use is left out before asking: without Nitro, any
//! but the server's own, and in a DM every one. Each reaction waits for
//! Discord's limits as any request does; a 429 waits as long as Discord
//! says and goes again, a few times at most, and an emoji Discord refuses
//! is skipped.

use std::time::Duration;

use anyhow::Result;
use serde_json::Value;

use crate::api::{Api, Refused};

/// How many times one reaction goes again after a 429, and the wait when
/// Discord doesn't say how long.
const PATIENCE: u32 = 5;
const BACKOFF: Duration = Duration::from_secs(2);

/// What one henchman did: the reactions that went, those left out as
/// custom emoji from another server it has no Nitro for, and those Discord
/// refused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reacted {
    pub done: u32,
    pub external: u32,
    pub refused: u32,
}

/// Where the logs of "react with all" go.
const LOG: &str = "backcord::henchmen";

/// A reaction as Discord's API takes it, `name:id` for a custom emoji,
/// split into its custom emoji's id, if it is one.
fn custom_id(emoji: &str) -> Option<&str> {
    emoji
        .rsplit_once(':')
        .map(|(_, id)| id)
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The emoji of `emojis` an account may react with: all with `nitro`;
/// otherwise Unicode ones and the custom ones among `own`, the ids of the
/// server's emoji.
pub fn usable<'a>(emojis: &'a [String], nitro: bool, own: &[String]) -> Vec<&'a str> {
    emojis
        .iter()
        .map(String::as_str)
        .filter(|emoji| {
            nitro || custom_id(emoji).is_none_or(|id| own.iter().any(|kept| kept == id))
        })
        .collect()
}

/// The ids of a server's emoji, as `GET /guilds/{id}/emojis` lists them.
fn emoji_ids(listed: &Value) -> Vec<String> {
    listed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|emoji| emoji["id"].as_str().map(str::to_owned))
        .collect()
}

/// The account with `token` (`who`, for the log) adds, or with `add` false takes back, each of
/// `emojis` (as Discord's API takes them) on the message `message` of
/// `channel`, in the server `guild` or a DM. None when it can't see the
/// channel; an error only when its login no longer works or Discord fails.
pub async fn react_all(
    who: &str,
    token: &str,
    guild: Option<&str>,
    channel: &str,
    message: &str,
    emojis: &[String],
    add: bool,
) -> Result<Option<Reacted>> {
    let api = Api::new(token.to_owned())?;
    if let Err(error) = api.channel(channel).await {
        return match refused(&error) {
            Some(status) if status != 401 => {
                tracing::info!(target: LOG, who, status, "a henchman can't see the channel");
                Ok(None)
            }
            _ => Err(error),
        };
    }
    // Taking back needs no check: Discord takes back only what it gave.
    let picked: Vec<&str> = if add {
        let nitro = api
            .current_user()
            .await
            .map(|me| me["premium_type"].as_u64().unwrap_or(0) > 0)
            .unwrap_or(false);
        let own = match guild {
            Some(guild) if !nitro => api
                .guild_emojis(guild)
                .await
                .map(|listed| emoji_ids(&listed))
                .unwrap_or_else(|error| {
                    tracing::info!(
                        target: LOG,
                        who,
                        error = format!("{error:#}"),
                        "a henchman couldn't list the server's emoji"
                    );
                    Vec::new()
                }),
            _ => Vec::new(),
        };
        let picked = usable(emojis, nitro, &own);
        let external: Vec<&str> = emojis
            .iter()
            .map(String::as_str)
            .filter(|emoji| !picked.contains(emoji))
            .collect();
        tracing::info!(
            target: LOG,
            who,
            nitro,
            servers_emoji = own.len(),
            ?picked,
            ?external,
            "a henchman picked its reactions"
        );
        picked
    } else {
        emojis.iter().map(String::as_str).collect()
    };
    let mut reacted = Reacted {
        external: u32::try_from(emojis.len() - picked.len()).unwrap_or(u32::MAX),
        ..Reacted::default()
    };
    for emoji in picked {
        let mut tries = 0;
        loop {
            match api.react(channel, message, emoji, add).await {
                Ok(()) => {
                    reacted.done += 1;
                    break;
                }
                Err(error) if slowed(&error) && tries < PATIENCE => {
                    tries += 1;
                    let wait = crate::api::slow_down(&error).unwrap_or(BACKOFF);
                    tokio::time::sleep(wait.min(crate::limits::MAX_WAIT)).await;
                }
                Err(error)
                    if refused(&error).is_some_and(|status| status != 401 && status != 429) =>
                {
                    tracing::info!(
                        target: LOG,
                        who,
                        emoji,
                        status = refused(&error),
                        error = format!("{error:#}"),
                        "Discord refused a henchman's reaction"
                    );
                    reacted.refused += 1;
                    break;
                }
                Err(error) => return Err(error),
            }
        }
    }
    tracing::info!(target: LOG, who, ?reacted, "a henchman is done");
    Ok(Some(reacted))
}

/// Whether Discord asked to wait: a 429, or a limit that holds longer than
/// BACKCORD waits on its own.
fn slowed(error: &anyhow::Error) -> bool {
    refused(error) == Some(429) || crate::api::slow_down(error).is_some()
}

/// The status Discord refused a request with, if it did.
fn refused(error: &anyhow::Error) -> Option<u16> {
    error
        .downcast_ref::<Refused>()
        .map(|refused| refused.0.as_u16())
        .filter(|status| (400..500).contains(status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_nitro_only_unicode_and_the_servers_own_emoji_go() {
        let emojis: Vec<String> = ["👍", "blob:111", "a_party:222", "x:y:333"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(usable(&emojis, true, &[]).len(), 4);
        assert_eq!(usable(&emojis, false, &[]), ["👍"]);
        assert_eq!(
            usable(&emojis, false, &["222".to_owned()]),
            ["👍", "a_party:222"]
        );
    }

    /// The case seen: a message whose reactions are all custom emoji from
    /// other servers (given by someone with Nitro) leaves a henchman
    /// without Nitro nothing to add, while the server's own and Unicode
    /// ones, with or without a variation selector, still go.
    #[test]
    fn other_servers_emoji_leave_a_henchman_without_nitro_nothing() {
        let emojis: Vec<String> = [
            "2blcuore:1508090097411555388",
            "skull_94:1454464415654215733",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let listed = serde_json::json!([{"id": "42", "name": "mine", "animated": false}]);
        assert!(usable(&emojis, false, &emoji_ids(&listed)).is_empty());
        let mixed: Vec<String> = [
            "mine:42",
            "\u{2764}\u{fe0f}",
            "\u{2764}",
            "2blcuore:1508090097411555388",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(
            usable(&mixed, false, &emoji_ids(&listed)),
            ["mine:42", "\u{2764}\u{fe0f}", "\u{2764}"]
        );
    }

    #[test]
    fn a_servers_emoji_ids_are_read_from_its_list() {
        let listed = serde_json::json!([{"id": "1", "name": "a"}, {"name": "b"}]);
        assert_eq!(emoji_ids(&listed), ["1"]);
    }
}
