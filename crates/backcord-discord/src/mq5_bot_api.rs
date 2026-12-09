//! Bot API Explorer's requests: one call to Discord's API with a bot's
//! token, as the person wrote it. The token goes to discord.com alone, in
//! the Authorization header Discord asks of bots; the request goes through
//! Security's proxy and encrypted DNS (net::configure), with no cookie and
//! nothing of the account BACKCORD runs as.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use reqwest::Client;

/// Discord's API for bots.
pub const API: &str = "https://discord.com/api/v10";
/// The methods offered.
pub const METHODS: [&str; 5] = ["GET", "POST", "PATCH", "PUT", "DELETE"];
/// The most of an answer read.
const LIMIT: usize = 1024 * 1024;

/// What Discord answered: its status, how long it took and its body, JSON
/// set out in lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub reason: String,
    pub ms: u64,
    pub body: String,
}

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            crate::net::configure(Client::builder())
                .user_agent("DiscordBot (https://github.com/discord/discord-api-docs, 10)")
                .timeout(Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

/// The address of a path as written: /users/@me, users/@me, or a whole
/// address under discord.com/api. Nothing else is asked.
pub fn address(path: &str) -> Result<String, String> {
    let path = path.trim();
    if path.is_empty() {
        return Err("Write a path, such as /users/@me.".into());
    }
    let whole = if let Some(rest) = path.strip_prefix("https://") {
        let under = [
            "discord.com/api/",
            "canary.discord.com/api/",
            "ptb.discord.com/api/",
        ]
        .iter()
        .any(|host| rest.starts_with(host));
        if !under {
            return Err("Only addresses under https://discord.com/api are asked.".into());
        }
        path.to_owned()
    } else if path.contains("://") {
        return Err("Only addresses under https://discord.com/api are asked.".into());
    } else {
        format!("{API}/{}", path.trim_start_matches('/'))
    };
    let url = url::Url::parse(&whole).map_err(|_| "That isn't a path.".to_owned())?;
    if url
        .host_str()
        .is_none_or(|host| !host.ends_with("discord.com"))
    {
        return Err("Only addresses under https://discord.com/api are asked.".into());
    }
    Ok(url.into())
}

/// A token as the header takes it: without the Bot the person may have
/// pasted before it.
pub fn bare_token(token: &str) -> &str {
    let token = token.trim();
    token.strip_prefix("Bot ").unwrap_or(token).trim()
}

/// An answer's body for reading: JSON set out in lines, anything else as
/// it came.
pub fn readable(body: &[u8]) -> String {
    match serde_json::from_slice::<serde_json::Value>(body) {
        Ok(json) => serde_json::to_string_pretty(&json).unwrap_or_default(),
        Err(_) => String::from_utf8_lossy(body).into_owned(),
    }
}

/// One call: the method, the path and, if any, a JSON body.
pub async fn call(
    token: String,
    method: String,
    path: String,
    body: String,
) -> Result<Answer, String> {
    let token = bare_token(&token);
    if token.is_empty() {
        return Err("Write the bot's token first.".into());
    }
    let address = address(&path)?;
    let method = reqwest::Method::from_bytes(method.trim().to_uppercase().as_bytes())
        .ok()
        .filter(|method| METHODS.contains(&method.as_str()))
        .ok_or("That method isn't offered.")?;
    let body = body.trim();
    if !body.is_empty() && serde_json::from_str::<serde_json::Value>(body).is_err() {
        return Err("The body isn't JSON.".into());
    }
    let client = client().ok_or("BACKCORD couldn't make its web client.")?;
    let mut request = client
        .request(method.clone(), address)
        .header("Authorization", format!("Bot {token}"));
    if !body.is_empty() && method != reqwest::Method::GET {
        request = request
            .header("Content-Type", "application/json")
            .body(body.to_owned());
    }
    let started = Instant::now();
    let mut answer = request
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    let status = answer.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = answer
        .chunk()
        .await
        .map_err(|error| error.without_url().to_string())?
    {
        if bytes.len() + chunk.len() > LIMIT {
            bytes.extend_from_slice(&chunk[..LIMIT - bytes.len()]);
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Answer {
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or_default().to_owned(),
        ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        body: readable(&bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_discords_api_is_asked() {
        assert_eq!(
            address(" users/@me ").as_deref(),
            Ok("https://discord.com/api/v10/users/@me")
        );
        assert_eq!(
            address("/guilds/1/channels?x=1").as_deref(),
            Ok("https://discord.com/api/v10/guilds/1/channels?x=1")
        );
        assert_eq!(
            address("https://discord.com/api/v9/gateway").as_deref(),
            Ok("https://discord.com/api/v9/gateway")
        );
        assert!(address("https://example.com/api/x").is_err());
        assert!(address("https://discord.com.evil.io/api/x").is_err());
        assert!(address("http://discord.com/api/x").is_err());
        assert!(address("").is_err());
    }

    #[test]
    fn a_token_loses_its_prefix_and_json_is_set_out() {
        assert_eq!(bare_token(" Bot abc.def "), "abc.def");
        assert_eq!(bare_token("abc"), "abc");
        assert_eq!(readable(br#"{"a":1}"#), "{\n  \"a\": 1\n}");
        assert_eq!(readable(b"plain"), "plain");
    }

    #[tokio::test]
    async fn a_call_without_a_token_or_with_a_bad_body_never_leaves() {
        let call = |token: &str, method: &str, body: &str| {
            call(
                token.into(),
                method.into(),
                "/users/@me".into(),
                body.into(),
            )
        };
        assert!(call("", "GET", "").await.is_err());
        assert_eq!(
            call("t", "POST", "{nope").await,
            Err("The body isn't JSON.".to_owned())
        );
        assert!(call("t", "TRACE", "").await.is_err());
    }
}
