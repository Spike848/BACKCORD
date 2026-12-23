//! Solo media and Solo testo, two plug-ins of BACKCORD's window (the
//! core's `auto_purge`): which messages of a chat one run deletes, read
//! from Discord's message objects.
//!
//! A message carries media when it has an attachment, a sticker, or an
//! embed of type `image`, `video` or `gifv` (a picture, a video or a
//! GIF a link shows on its own), or forwards a message that does. A
//! message with words and media counts as media: Solo media keeps it and
//! Solo testo deletes it. Everything else, a poll among them, counts as
//! text.
//!
//! Only a plain message or a reply (types 0 and 19) is ever deleted, never
//! a pinned one, and someone else's only with `others`, which the caller
//! grants where the account may manage messages.

use serde_json::Value;

/// What a chat keeps: Solo media keeps media, Solo testo text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Media,
    Text,
}

/// Whether the message object `message` carries media, as the module's
/// doc says.
pub fn has_media(message: &Value) -> bool {
    let listed = |key: &str| {
        message[key]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    };
    if listed("attachments") || listed("sticker_items") || listed("stickers") {
        return true;
    }
    let shown = message["embeds"].as_array().is_some_and(|embeds| {
        embeds
            .iter()
            .any(|embed| matches!(embed["type"].as_str(), Some("image" | "video" | "gifv")))
    });
    shown
        || message["message_snapshots"]
            .as_array()
            .is_some_and(|snapshots| {
                snapshots
                    .iter()
                    .any(|snapshot| has_media(&snapshot["message"]))
            })
}

/// Whether a run that keeps `keep` deletes `message`, for the account
/// `me`, others' messages too with `others`.
pub fn due(message: &Value, keep: Keep, me: &str, others: bool) -> bool {
    let kind = message["type"].as_u64().unwrap_or(u64::MAX);
    if !matches!(kind, 0 | 19) || message["pinned"].as_bool() == Some(true) {
        return false;
    }
    let author = message["author"]["id"].as_str().unwrap_or_default();
    if author.is_empty() || (author != me && !others) {
        return false;
    }
    match keep {
        Keep::Media => !has_media(message),
        Keep::Text => has_media(message),
    }
}

/// How long Discord may take to add a link's embed to a message.
const EMBED_WAIT_MS: u64 = 60_000;

/// Whether what `message` carries can't be told yet at `now_ms` (Unix
/// milliseconds): sent less than a minute ago with a link, whose picture,
/// video or GIF Discord adds to it a moment later. A run leaves it to the
/// next one.
pub fn unsettled(message: &Value, now_ms: u64) -> bool {
    let sent = message["id"]
        .as_str()
        .and_then(|id| id.parse::<u64>().ok())
        .map_or(0, |id| (id >> 22) + crate::message::DISCORD_EPOCH_MS);
    now_ms.saturating_sub(sent) < EMBED_WAIT_MS
        && !has_media(message)
        && message["content"]
            .as_str()
            .is_some_and(|words| words.contains("http://") || words.contains("https://"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn message(extra: Value) -> Value {
        let mut message = json!({"id": "1", "type": 0, "content": "hi", "author": {"id": "me"}});
        if let (Some(message), Value::Object(extra)) = (message.as_object_mut(), extra) {
            message.extend(extra);
        }
        message
    }

    #[test]
    fn media_is_attachments_stickers_and_picture_embeds() {
        assert!(!has_media(&message(json!({}))));
        assert!(has_media(&message(json!({"attachments": [{"id": "2"}]}))));
        assert!(has_media(&message(json!({"sticker_items": [{"id": "3"}]}))));
        for kind in ["image", "video", "gifv"] {
            assert!(
                has_media(&message(json!({"embeds": [{"type": kind}]}))),
                "{kind}"
            );
        }
        // A link's card with words and a thumbnail is text.
        assert!(!has_media(&message(
            json!({"embeds": [{"type": "article"}, {"type": "rich"}]})
        )));
        assert!(!has_media(&message(
            json!({"attachments": [], "embeds": []})
        )));
        // A forward of a picture carries it.
        assert!(has_media(&message(json!({
            "message_snapshots": [{"message": {"attachments": [{"id": "4"}]}}]
        }))));
    }

    #[test]
    fn a_link_just_sent_waits_for_its_embed() {
        let now = crate::message::DISCORD_EPOCH_MS + 10_000_000;
        let at = |before: u64| ((10_000_000 - before) << 22).to_string();
        let link = "https://tenor.com/view/1";
        let fresh = message(json!({"id": at(5_000), "content": link}));
        assert!(unsettled(&fresh, now));
        assert!(!unsettled(&fresh, now + 60_000), "a minute later");
        assert!(!unsettled(
            &message(json!({"id": at(5_000), "content": link, "embeds": [{"type": "gifv"}]})),
            now
        ));
        assert!(
            !unsettled(&message(json!({"id": at(5_000)})), now),
            "no link"
        );
    }

    #[test]
    fn words_with_media_count_as_media() {
        let both = message(json!({"content": "look", "attachments": [{"id": "2"}]}));
        assert!(!due(&both, Keep::Media, "me", false));
        assert!(due(&both, Keep::Text, "me", false));
        let words = message(json!({}));
        assert!(due(&words, Keep::Media, "me", false));
        assert!(!due(&words, Keep::Text, "me", false));
    }

    #[test]
    fn pinned_system_and_others_messages_stay() {
        let pinned = message(json!({"pinned": true}));
        assert!(!due(&pinned, Keep::Media, "me", true));
        let joined = message(json!({"type": 7}));
        assert!(!due(&joined, Keep::Media, "me", true));
        let reply = message(json!({"type": 19}));
        assert!(due(&reply, Keep::Media, "me", false));
        let theirs = message(json!({"author": {"id": "bob"}}));
        assert!(!due(&theirs, Keep::Media, "me", false));
        assert!(due(&theirs, Keep::Media, "me", true));
    }
}
