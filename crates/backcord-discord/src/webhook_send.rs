//! Webhook Send and Embed Builder, in Plugins: a message, with an embed
//! made of the fields filled in, posted to a Discord webhook's address, and
//! the embed's JSON for a webhook or a bot. A webhook needs no account: the
//! address is all it takes, so nothing of the account goes with it. The
//! request goes through Security's proxy and encrypted DNS
//! (`net::configure`), only to Discord's own webhook addresses.

use std::{sync::OnceLock, time::Duration};

use reqwest::Client;
use serde_json::{Map, Value, json};

/// An embed as the fields have it; an empty field is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Embed {
    pub title: String,
    pub description: String,
    pub url: String,
    /// As written: `#rrggbb`, `rrggbb` or a decimal number.
    pub color: String,
    pub author: String,
    pub footer: String,
    pub image: String,
    pub thumbnail: String,
}

/// What a webhook posts: its text, the name and avatar it posts as, and an
/// embed unless it's empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Post {
    pub content: String,
    pub username: String,
    pub avatar_url: String,
    pub embed: Embed,
}

/// The colour written, as the number an embed takes.
pub fn parse_color(written: &str) -> Option<u32> {
    let written = written.trim();
    if let Some(hex) = written.strip_prefix('#') {
        return (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok())?;
    }
    if written.len() == 6
        && written.chars().any(|c| c.is_ascii_alphabetic())
        && let Ok(value) = u32::from_str_radix(written, 16)
    {
        return Some(value);
    }
    written.parse().ok().filter(|value| *value <= 0xff_ff_ff)
}

impl Embed {
    /// Whether no field is filled in.
    pub fn is_empty(&self) -> bool {
        self.json().as_object().is_none_or(Map::is_empty)
    }

    /// The embed as Discord takes it.
    pub fn json(&self) -> Value {
        let mut embed = Map::new();
        let mut put = |key: &str, value: Value| {
            embed.insert(key.to_owned(), value);
        };
        let filled = |text: &str| {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        if let Some(title) = filled(&self.title) {
            put("title", json!(title));
        }
        if let Some(description) = filled(&self.description) {
            put("description", json!(description.replace("\\n", "\n")));
        }
        if let Some(url) = filled(&self.url) {
            put("url", json!(url));
        }
        if let Some(color) = parse_color(&self.color) {
            put("color", json!(color));
        }
        if let Some(author) = filled(&self.author) {
            put("author", json!({ "name": author }));
        }
        if let Some(footer) = filled(&self.footer) {
            put("footer", json!({ "text": footer }));
        }
        if let Some(image) = filled(&self.image) {
            put("image", json!({ "url": image }));
        }
        if let Some(thumbnail) = filled(&self.thumbnail) {
            put("thumbnail", json!({ "url": thumbnail }));
        }
        Value::Object(embed)
    }
}

impl Post {
    /// The body a webhook takes; mentions in it ping nobody.
    pub fn json(&self) -> Value {
        let mut body = Map::new();
        let content = self.content.trim().replace("\\n", "\n");
        if !content.is_empty() {
            body.insert("content".into(), json!(content));
        }
        if !self.username.trim().is_empty() {
            body.insert("username".into(), json!(self.username.trim()));
        }
        if !self.avatar_url.trim().is_empty() {
            body.insert("avatar_url".into(), json!(self.avatar_url.trim()));
        }
        if !self.embed.is_empty() {
            body.insert("embeds".into(), json!([self.embed.json()]));
        }
        body.insert("allowed_mentions".into(), json!({ "parse": [] }));
        Value::Object(body)
    }

    /// Whether there's anything to post: text or an embed.
    pub fn is_empty(&self) -> bool {
        self.content.trim().is_empty() && self.embed.is_empty()
    }
}

/// Whether `address` is a Discord webhook's: HTTPS, on Discord's own
/// domain, under `/api/webhooks/` with its id and token.
pub fn valid_webhook(address: &str) -> bool {
    let Ok(url) = url::Url::parse(address.trim()) else {
        return false;
    };
    let host_ok = matches!(
        url.host_str(),
        Some(
            "discord.com"
                | "discordapp.com"
                | "canary.discord.com"
                | "ptb.discord.com"
                | "canary.discordapp.com"
                | "ptb.discordapp.com"
        )
    );
    let mut parts = url.path().trim_matches('/').split('/');
    let path_ok = parts.next() == Some("api")
        && {
            let mut next = parts.next();
            // A versioned path, such as /api/v10/webhooks/.
            if next.is_some_and(|part| part.starts_with('v') && part[1..].parse::<u8>().is_ok()) {
                next = parts.next();
            }
            next == Some("webhooks")
        }
        && parts
            .next()
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        && parts.next().is_some_and(|token| !token.is_empty())
        && parts.next().is_none();
    url.scheme() == "https" && host_ok && path_ok && url.username().is_empty()
}

/// The webhook's id, from its address, to name it without its token.
pub fn webhook_id(address: &str) -> Option<String> {
    let url = url::Url::parse(address.trim()).ok()?;
    let mut parts: Vec<&str> = url.path().trim_matches('/').split('/').collect();
    parts.pop()?;
    parts.pop().map(str::to_owned)
}

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            crate::net::configure(Client::builder())
                .user_agent("BACKCORD")
                .timeout(Duration::from_secs(20))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

/// Posts `post` to the webhook at `address`.
pub async fn send(address: String, post: Post) -> Result<(), String> {
    if !valid_webhook(&address) {
        return Err("That isn't a Discord webhook's address.".into());
    }
    if post.is_empty() {
        return Err("Write a message or fill in the embed first.".into());
    }
    let client = client().ok_or("BACKCORD couldn't make its web client.")?;
    let answer = client
        .post(address.trim())
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(post.json().to_string())
        .send()
        .await
        .map_err(|error| {
            if error.is_connect() {
                "Can't reach Discord. Check the internet connection.".to_owned()
            } else {
                "Discord didn't answer. The message may have been posted: look before sending it again."
                    .to_owned()
            }
        })?;
    if answer.status().is_success() {
        return Ok(());
    }
    Err(refusal(answer).await)
}

/// What Discord's refusal says, for the person.
async fn refusal(answer: reqwest::Response) -> String {
    let status = answer.status();
    let body = crate::file_fetch::read(answer, crate::file_fetch::REFUSAL)
        .await
        .unwrap_or_default();
    let said = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if said.is_empty() {
        format!("Discord answered {status}.")
    } else {
        format!("Discord answered {status}: {said}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_refusal_without_end_is_left_and_still_told() {
        use crate::file_fetch::{endless, ends};
        let answer = endless("400 Bad Request").await.send().await.unwrap();
        assert_eq!(
            ends(refusal(answer)).await,
            "Discord answered 400 Bad Request."
        );
    }

    #[test]
    fn colours_read_as_hex_or_decimal() {
        assert_eq!(parse_color("#5865f2"), Some(0x5865f2));
        assert_eq!(parse_color("5865f2"), Some(0x5865f2));
        assert_eq!(parse_color("16711680"), Some(0xff0000));
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color("99999999"), None);
        assert_eq!(parse_color(""), None);
    }

    #[test]
    fn an_embed_keeps_only_what_is_filled_in() {
        let embed = Embed {
            title: " Hi ".into(),
            color: "#ff0000".into(),
            footer: "small".into(),
            ..Embed::default()
        };
        assert_eq!(
            embed.json(),
            json!({ "title": "Hi", "color": 0xff0000, "footer": { "text": "small" } })
        );
        assert!(Embed::default().is_empty());
        let post = Post {
            content: "line\\nnext".into(),
            embed,
            ..Post::default()
        };
        let body = post.json();
        assert_eq!(body["content"], "line\nnext");
        assert_eq!(body["embeds"][0]["title"], "Hi");
        assert_eq!(body["allowed_mentions"]["parse"], json!([]));
        assert!(body.get("username").is_none());
    }

    #[test]
    fn only_discord_webhooks_are_taken() {
        assert!(valid_webhook(
            "https://discord.com/api/webhooks/123/abc-DEF_1"
        ));
        assert!(valid_webhook(
            "https://canary.discord.com/api/v10/webhooks/123/abc"
        ));
        assert!(!valid_webhook("http://discord.com/api/webhooks/123/abc"));
        assert!(!valid_webhook(
            "https://discord.com.evil.io/api/webhooks/123/abc"
        ));
        assert!(!valid_webhook("https://discord.com/api/webhooks/123"));
        assert!(!valid_webhook("https://discord.com/api/users/@me"));
        assert!(!valid_webhook("https://discord.com/api/webhooks/12x/abc"));
        assert_eq!(
            webhook_id("https://discord.com/api/webhooks/123/abc").as_deref(),
            Some("123")
        );
    }
}
