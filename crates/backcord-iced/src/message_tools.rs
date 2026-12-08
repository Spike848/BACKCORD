//! Testcord's message menu tools: Export Message's file, Find Reply's and
//! Last Active's messages to jump to.

use std::{path::PathBuf, sync::Arc};

use backcord_core::{application::AppState, chat::ChatMessage};

/// Export Message: the message `item` as text in a file in Downloads, its
/// author, time, link, text, attachments and reactions; where it went.
pub fn export(state: &AppState, item: &str) -> Result<PathBuf, String> {
    let message = state
        .message(item)
        .ok_or_else(|| "it isn't loaded".to_owned())?;
    let folder =
        backcord_core::chat_export::downloads().ok_or_else(|| "no Downloads folder".to_owned())?;
    let link = state.message_link(item);
    let id = link
        .as_ref()
        .map(|(_, id)| id.clone())
        .unwrap_or_else(|| file_safe(item));
    let path = folder.join(format!("message-{id}.txt"));
    std::fs::write(&path, exported(message, link.map(|(link, _)| link)))
        .map_err(|error| error.to_string())?;
    Ok(path)
}

/// A message as Export Message writes it.
pub fn exported(message: &ChatMessage, link: Option<String>) -> String {
    let mut out = String::new();
    out.push_str(&format!("Author: {}", message.author));
    if let Some(user) = backcord_core::discord::sender_user(&message.sender) {
        out.push_str(&format!(" ({user})"));
    }
    out.push('\n');
    let sent = if message.timestamp == 0 {
        message.time.clone()
    } else {
        backcord_core::clock::sent(
            message.timestamp,
            backcord_core::clock::now_ms() / 1000,
            false,
            true,
        )
    };
    out.push_str(&format!("Sent: {sent}\n"));
    if let Some(link) = link {
        out.push_str(&format!("Link: {link}\n"));
    }
    if message.edited {
        out.push_str("Edited: yes\n");
    }
    if let Some(reply) = &message.reply {
        out.push_str(&format!("Reply to: {} — {}\n", reply.author, reply.body));
    }
    out.push('\n');
    out.push_str(&message.body);
    out.push('\n');
    if !message.attachments.is_empty() {
        out.push_str("\nAttachments:\n");
        for attachment in &message.attachments {
            match &attachment.url {
                Some(url) => out.push_str(&format!("- {} {url}\n", attachment.name)),
                None => out.push_str(&format!("- {}\n", attachment.name)),
            }
        }
    }
    if !message.reactions.is_empty() {
        out.push_str("\nReactions:");
        for reaction in &message.reactions {
            out.push_str(&format!(
                " {} {}",
                reaction.key,
                reaction.count + reaction.burst
            ));
        }
        out.push('\n');
    }
    out
}

/// `text` with only what a file's name may have.
fn file_safe(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Find Reply: the first of `messages` that replies to `item`.
pub fn first_reply(messages: &[Arc<ChatMessage>], item: &str) -> Option<String> {
    messages
        .iter()
        .find(|message| {
            message
                .reply
                .as_ref()
                .and_then(|reply| reply.item.as_deref())
                == Some(item)
        })
        .map(|message| message.item.clone())
}

/// Last Active: the newest of `messages` by the author of `item`.
pub fn last_of_author(messages: &[Arc<ChatMessage>], item: &str) -> Option<String> {
    let sender = &messages.iter().find(|message| message.item == item)?.sender;
    if sender.is_empty() {
        return None;
    }
    messages
        .iter()
        .rev()
        .find(|message| &message.sender == sender)
        .map(|message| message.item.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(item: &str, sender: &str, reply: Option<&str>) -> Arc<ChatMessage> {
        Arc::new(ChatMessage {
            item: item.into(),
            sender: sender.into(),
            author: sender.into(),
            body: format!("text of {item}"),
            reply: reply.map(|to| backcord_core::chat::Reply {
                item: Some(to.into()),
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    #[test]
    fn the_first_reply_and_the_last_message_are_found() {
        let messages = vec![
            said("d:1", "discord:a", None),
            said("d:2", "discord:b", Some("d:1")),
            said("d:3", "discord:a", Some("d:1")),
            said("d:4", "discord:b", None),
        ];
        assert_eq!(first_reply(&messages, "d:1").as_deref(), Some("d:2"));
        assert_eq!(first_reply(&messages, "d:4"), None);
        assert_eq!(last_of_author(&messages, "d:1").as_deref(), Some("d:3"));
        assert_eq!(last_of_author(&messages, "d:2").as_deref(), Some("d:4"));
    }

    #[test]
    fn an_exported_message_has_its_author_link_and_text() {
        let message = said("d:9", "discord:42", None);
        let out = exported(&message, Some("https://discord.com/channels/1/2/9".into()));
        assert!(out.starts_with("Author: discord:42 (42)\n"), "{out}");
        assert!(out.contains("Link: https://discord.com/channels/1/2/9\n"));
        assert!(out.contains("\ntext of d:9\n"));
    }
}
