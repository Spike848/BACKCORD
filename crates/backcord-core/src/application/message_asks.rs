//! Questions asked before acting on a message for everyone, as Discord's
//! client asks them: Remove All Reactions and Remove Reactions for one
//! emoji (a moderator's, from the message's menu and the Reactions
//! window), and Remove All Embeds (the author's or a moderator's, from the
//! X over a message's embeds; Shift skips the question).

use super::*;
use crate::chat::{Delivery, Permission};

/// What's asked about a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageAsk {
    RemoveAllReactions,
    /// Every one of a reaction, by its key.
    RemoveReactions(String),
    RemoveEmbeds,
}

/// A question about a message, by its item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub item: String,
    pub ask: MessageAsk,
}

impl Application {
    /// Whether this account may remove others' reactions to `item`: a
    /// Discord message with reactions in a channel where it may manage
    /// messages.
    pub fn removes_reactions(&self, item: &str) -> bool {
        let Some(room) = self.state.room_of(item) else {
            return false;
        };
        self.state
            .message(item)
            .is_some_and(|message| !message.reactions.is_empty() && !message.deleted)
            && Network::of(room) == Network::Discord
            && (self.state.preview || self.may(room, Permission::ManageMessages))
    }

    /// Whether this account may remove `item`'s embeds: a Discord message
    /// with embeds, its own or, with Manage Messages, anyone's.
    pub fn removes_embeds(&self, item: &str) -> bool {
        let Some(room) = self.state.room_of(item) else {
            return false;
        };
        self.state.message(item).is_some_and(|message| {
            !message.embeds.is_empty()
                && !message.deleted
                && message.delivery == Delivery::default()
                && (message.own || self.state.preview || self.may(room, Permission::ManageMessages))
        }) && Network::of(room) == Network::Discord
    }

    /// Asks before acting on `item` for everyone, if this account may.
    pub(super) fn ask_about_message(&mut self, item: String, ask: MessageAsk) -> Vec<Effect> {
        let may = match &ask {
            MessageAsk::RemoveAllReactions => self.removes_reactions(&item),
            MessageAsk::RemoveReactions(key) => {
                self.removes_reactions(&item)
                    && self
                        .state
                        .message(&item)
                        .is_some_and(|message| message.reactions.iter().any(|r| &r.key == key))
            }
            MessageAsk::RemoveEmbeds => self.removes_embeds(&item),
        };
        if may {
            self.state.asked = Some(Asked { item, ask });
        }
        vec![]
    }

    /// The question's answer: what it asked done, or nothing.
    pub(super) fn answer_about_message(&mut self, yes: bool) -> Vec<Effect> {
        match self.state.asked.take() {
            Some(Asked { item, ask }) if yes => self.act_on_message(item, ask),
            _ => vec![],
        }
    }

    /// Does what `ask` names to `item` without asking, as Shift on the
    /// embeds' X does.
    pub(super) fn act_on_message(&mut self, item: String, ask: MessageAsk) -> Vec<Effect> {
        let allowed = match &ask {
            MessageAsk::RemoveEmbeds => self.removes_embeds(&item),
            _ => self.removes_reactions(&item),
        };
        let Some(room) = self.state.room_of(&item).cloned().filter(|_| allowed) else {
            return vec![];
        };
        if self.state.preview {
            self.update_sample(&room, &item, |message| match &ask {
                MessageAsk::RemoveAllReactions => message.reactions.clear(),
                MessageAsk::RemoveReactions(key) => {
                    message.reactions.retain(|reaction| &reaction.key != key);
                }
                MessageAsk::RemoveEmbeds => message.embeds.clear(),
            });
            return vec![];
        }
        vec![Effect::Backend(match ask {
            MessageAsk::RemoveAllReactions => Command::RemoveReactions {
                room,
                item,
                key: None,
            },
            MessageAsk::RemoveReactions(key) => Command::RemoveReactions {
                room,
                item,
                key: Some(key),
            },
            MessageAsk::RemoveEmbeds => Command::SuppressEmbeds { room, item },
        })]
    }
}

/// A text file's preview in its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilePreview {
    Loading,
    /// Its start, and whether the file goes on past it.
    Shown(Arc<str>, bool),
    Failed(&'static str),
}

/// The key of a message's attachment's preview in
/// [`AppState::file_previews`].
pub fn file_preview_key(item: &str, index: usize) -> String {
    format!("{item}/{index}")
}

impl Application {
    /// Shows a text file's first lines, downloading them the first time,
    /// or hides them, and lets them go.
    pub(super) fn preview_file(&mut self, item: String, index: usize) -> Vec<Effect> {
        let key = file_preview_key(&item, index);
        if self.state.file_previews.remove(&key).is_some() {
            return vec![];
        }
        let Some(attachment) = self
            .state
            .message(&item)
            .and_then(|message| message.attachments.get(index))
        else {
            return vec![];
        };
        if !crate::chat::is_text_file(&attachment.name)
            || attachment
                .size
                .is_some_and(|size| size > crate::chat::FILE_PREVIEW_LIMIT)
        {
            return vec![];
        }
        if self.state.preview {
            let sample = "fn main() {\n    println!(\"Hello from BACKCORD\");\n}\n";
            self.state
                .file_previews
                .insert(key, FilePreview::Shown(sample.into(), false));
            return vec![];
        }
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        self.state.file_previews.insert(key, FilePreview::Loading);
        vec![Effect::Backend(Command::PreviewFile { room, item, index })]
    }
}
