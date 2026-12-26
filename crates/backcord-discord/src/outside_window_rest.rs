//! What BACKCORD's command line, IRC bridge, folder mirror and headless
//! panel (`outside_window` plug-ins) ask of Discord's API beside what the window
//! asks, and the short form they hand messages on in.

use anyhow::{Result, bail};
use reqwest::Method;
use serde_json::{Value, json};

use crate::api::{Api, Sending, Upload};

/// The most characters Discord takes in one message without Nitro.
pub const MESSAGE_LIMIT: usize = 2000;

impl Api {
    /// The servers this account is in, as partial guild objects.
    pub async fn outside_window_guilds(&self) -> Result<Vec<Value>> {
        match self
            .json(self.request(Method::GET, "/users/@me/guilds"))
            .await?
        {
            Value::Array(guilds) => Ok(guilds),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// This account's DMs and group DMs, as channel objects.
    pub async fn outside_window_dms(&self) -> Result<Vec<Value>> {
        match self
            .json(self.request(Method::GET, "/users/@me/channels"))
            .await?
        {
            Value::Array(channels) => Ok(channels),
            _ => bail!("could not understand Discord's answer"),
        }
    }

    /// One channel or thread, as a channel object.
    pub async fn outside_window_channel(&self, channel: &str) -> Result<Value> {
        if !is_snowflake(channel) {
            bail!("a channel id is a number");
        }
        let path = format!("/channels/{channel}");
        self.json(self.request(Method::GET, &path)).await
    }

    /// Sends `content` to `channel`, cut into messages Discord takes, with
    /// `files` (name and bytes) on the last; the messages sent.
    pub async fn outside_window_send(
        &self,
        channel: &str,
        content: &str,
        files: Vec<(String, Vec<u8>)>,
        reply: Option<&str>,
        silent: bool,
    ) -> Result<Vec<Value>> {
        if !is_snowflake(channel) {
            bail!("a channel id is a number");
        }
        let mut uploads: Vec<Upload> = Vec::new();
        for (name, data) in files {
            match self.upload(channel, &name, data, None).await {
                Ok(upload) => uploads.push(upload),
                Err(error) => {
                    for upload in &uploads {
                        let _ = self.discard(upload).await;
                    }
                    return Err(error);
                }
            }
        }
        let mut parts = split(content, MESSAGE_LIMIT);
        if parts.is_empty() {
            if uploads.is_empty() {
                bail!("nothing to send");
            }
            parts.push(String::new());
        }
        let last = parts.len() - 1;
        let mut sent = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let nonce = nonce();
            let sending = Sending {
                nonce: &nonce,
                reply: if index == 0 { reply } else { None },
                ping_reply: false,
                silent,
                tts: false,
                progress: None,
            };
            let files: &[Upload] = if index == last { &uploads } else { &[] };
            match self.send(None, channel, part, sending, files).await {
                Ok(message) => sent.push(message),
                Err(error) => {
                    for upload in &uploads {
                        let _ = self.discard(upload).await;
                    }
                    if sent.is_empty() {
                        return Err(error);
                    }
                    let said = format!(
                        "only the first {} of {} parts were sent",
                        sent.len(),
                        parts.len()
                    );
                    return Err(error.context(said));
                }
            }
        }
        Ok(sent)
    }
}

/// A nonce as Discord's client makes one, from the time.
pub fn nonce() -> String {
    crate::message::nonce()
}

/// Whether `id` is written as a Discord id is.
pub fn is_snowflake(id: &str) -> bool {
    !id.is_empty() && id.len() <= 20 && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// Orders two ids as Discord made them.
pub fn id_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// `text` in parts of at most `limit` characters, cut at a line's end
/// where there's one, else at a space in the second half; no empty parts.
pub fn split(text: &str, limit: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        if rest.chars().count() <= limit {
            parts.push(rest.to_owned());
            break;
        }
        let end = rest
            .char_indices()
            .nth(limit)
            .map_or(rest.len(), |(at, _)| at);
        let window = &rest[..end];
        let cut = window
            .rfind('\n')
            .filter(|at| *at > 0)
            .or_else(|| window.rfind(' ').filter(|at| *at >= end / 2))
            .unwrap_or(end);
        let (part, next) = rest.split_at(cut);
        let part = part.trim_end();
        if !part.is_empty() {
            parts.push(part.to_owned());
        }
        rest = next.trim_start();
    }
    parts
}

/// The name a person goes by: their display name, or their username.
pub fn person_name(user: &Value) -> String {
    user["global_name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| user["username"].as_str())
        .unwrap_or("unknown")
        .to_owned()
}

/// A DM's or group DM's name: its own, or its people's.
pub fn dm_name(channel: &Value) -> String {
    if let Some(name) = channel["name"].as_str().filter(|name| !name.is_empty()) {
        return name.to_owned();
    }
    let names: Vec<String> = channel["recipients"]
        .as_array()
        .map(|people| people.iter().map(person_name).collect())
        .unwrap_or_default();
    if names.is_empty() {
        "DM".to_owned()
    } else {
        names.join(", ")
    }
}

/// A message in the short form the command line prints and the bridge and
/// mirror use: who, what, when, its files and what it replies to.
pub fn line(message: &Value) -> Value {
    let author = &message["author"];
    let files: Vec<Value> = message["attachments"]
        .as_array()
        .map(|files| {
            files
                .iter()
                .map(|file| json!({"name": file["filename"], "url": file["url"]}))
                .collect()
        })
        .unwrap_or_default();
    let mut line = json!({
        "id": message["id"],
        "channel_id": message["channel_id"],
        "author_id": author["id"],
        "author": author["username"],
        "author_name": person_name(author),
        "bot": author["bot"].as_bool().unwrap_or(false),
        "content": message["content"].as_str().unwrap_or_default(),
        "timestamp": message["timestamp"],
        "edited_timestamp": message["edited_timestamp"],
        "attachments": files,
        "type": message["type"],
    });
    if let Some(guild) = message["guild_id"].as_str() {
        line["guild_id"] = guild.into();
    }
    if let Some(reply) = message["message_reference"]["message_id"].as_str() {
        line["reply_to"] = reply.into();
    }
    let embeds = message["embeds"].as_array().map_or(0, Vec::len);
    if embeds > 0 {
        line["embeds"] = embeds.into();
    }
    line
}

/// A message's text with its files' links after it, as a plain client
/// shows it.
pub fn plain_text(line: &Value) -> String {
    let mut text = line["content"].as_str().unwrap_or_default().to_owned();
    for file in line["attachments"].as_array().into_iter().flatten() {
        if let Some(url) = file["url"].as_str() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(url);
        }
    }
    if text.is_empty() && line["embeds"].as_u64().unwrap_or(0) > 0 {
        text.push_str("[embed]");
    }
    text
}

/// `messages` oldest first, as Discord numbers them.
pub fn oldest_first(mut messages: Vec<Value>) -> Vec<Value> {
    messages.sort_by(|a, b| {
        id_order(
            a["id"].as_str().unwrap_or_default(),
            b["id"].as_str().unwrap_or_default(),
        )
    });
    messages
}

/// Whether a channel object is one messages are written in: a text,
/// announcement or voice channel's chat, or a thread.
pub fn has_messages(channel: &Value) -> bool {
    matches!(
        channel["type"].as_u64(),
        Some(0 | 1 | 2 | 3 | 5 | 10 | 11 | 12)
    )
}

/// What `ask` gets, asked again after `wait` for as long as it fails, as
/// with no network yet when BACKCORD starts with the PC; `say` tells why
/// each time. None once Discord refuses the login: asking again won't help.
pub async fn until_answered<T, Asked>(
    wait: std::time::Duration,
    say: impl Fn(String),
    mut ask: impl FnMut() -> Asked,
) -> Option<T>
where
    Asked: Future<Output = Result<T>>,
{
    loop {
        match ask().await {
            Ok(answer) => return Some(answer),
            Err(error) => {
                say(format!("{error:#}"));
                if error
                    .downcast_ref::<crate::api::Refused>()
                    .is_some_and(|refused| refused.0 == reqwest::StatusCode::UNAUTHORIZED)
                {
                    return None;
                }
            }
        }
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn what_failed_is_asked_again_until_the_login_is_refused() {
        let wait = std::time::Duration::ZERO;
        let said = std::cell::RefCell::new(Vec::new());
        let mut asked = 0;
        let answer = until_answered(
            wait,
            |error| said.borrow_mut().push(error),
            || {
                asked += 1;
                let turn = asked;
                async move {
                    if turn < 3 {
                        bail!("no network {turn}");
                    }
                    Ok(turn)
                }
            },
        )
        .await;
        assert_eq!(answer, Some(3));
        assert_eq!(*said.borrow(), ["no network 1", "no network 2"]);
        let mut asked = 0;
        let refused: Option<()> = until_answered(
            wait,
            |_| {},
            || {
                asked += 1;
                async {
                    let status = reqwest::StatusCode::UNAUTHORIZED;
                    Err(anyhow::Error::from(crate::api::Refused(status)))
                }
            },
        )
        .await;
        assert_eq!((refused, asked), (None, 1));
    }

    #[test]
    fn long_text_is_cut_where_it_breaks() {
        assert!(split("   ", 10).is_empty());
        assert_eq!(split("short", 10), ["short"]);
        assert_eq!(split("aaaa bbbb cccc", 10), ["aaaa bbbb", "cccc"]);
        assert_eq!(split("abcdefghijkl", 5), ["abcde", "fghij", "kl"]);
        assert_eq!(split("one\ntwo three", 9), ["one", "two three"]);
        let long = "é".repeat(4001);
        let parts = split(&long, MESSAGE_LIMIT);
        assert_eq!(parts.len(), 3);
        assert!(
            parts
                .iter()
                .all(|part| part.chars().count() <= MESSAGE_LIMIT)
        );
    }

    #[test]
    fn ids_sort_as_numbers() {
        let messages = vec![
            json!({"id": "100"}),
            json!({"id": "99"}),
            json!({"id": "101"}),
        ];
        let sorted: Vec<String> = oldest_first(messages)
            .iter()
            .map(|message| message["id"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(sorted, ["99", "100", "101"]);
        assert!(is_snowflake("123"));
        assert!(!is_snowflake("12a"));
        assert!(!is_snowflake(""));
    }

    #[test]
    fn a_message_line_keeps_what_scripts_need() {
        let message = json!({
            "id": "5", "channel_id": "7", "content": "hi",
            "timestamp": "2026-01-01T00:00:00+00:00",
            "author": {"id": "9", "username": "ann", "global_name": "Ann"},
            "attachments": [{"filename": "a.png", "url": "https://cdn/a.png"}],
            "message_reference": {"message_id": "4"},
        });
        let line = line(&message);
        assert_eq!(line["author"], "ann");
        assert_eq!(line["author_name"], "Ann");
        assert_eq!(line["reply_to"], "4");
        assert_eq!(plain_text(&line), "hi https://cdn/a.png");
        assert_eq!(
            dm_name(
                &json!({"recipients": [{"username": "bo"}, {"username": "cy", "global_name": ""}]})
            ),
            "bo, cy"
        );
    }
}
