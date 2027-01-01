//! Questions asked before acting on a message for everyone, as Discord's
//! client asks them: Remove All Reactions and Remove Reactions for one
//! emoji (a moderator's, from the message's menu and the Reactions
//! window), and Remove All Embeds (the author's or a moderator's, from the
//! X over a message's embeds; Shift skips the question), and Unpin Message
//! (from the X on a pinned message's card in the pins; Shift skips it).
//! And, from a command named in a message ("used /roll"), whether to clear
//! what the composer holds for it, as Discord's client asks. And whether
//! a game or program may send invites from the account (`oauth::rpc_ask`),
//! and whether an Activity may be authorized with it (`activity_host`).

use super::*;
use crate::chat::{Delivery, Permission};

/// What an Activity open here asks to do with the account: its question's
/// id, the account's, the Activity's application by id and name, and the
/// scopes it would be authorized for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityConsent {
    pub id: u64,
    pub account: String,
    pub application: String,
    pub name: String,
    pub scopes: Vec<String>,
}

/// What's asked about a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageAsk {
    RemoveAllReactions,
    /// Every one of a reaction, by its key.
    RemoveReactions(String),
    RemoveEmbeds,
    /// Take it out of its channel's pinned messages, from the pins' list.
    Unpin,
    /// Clear the composer's text for the command of this name, which a
    /// message's "used /name" offers; the item asked about is empty.
    UseCommand(String),
    /// Leave the command being written for a bot's text command, this one,
    /// from a person's menu; the item asked about is empty.
    BotCommand(String),
    /// Let a program on this computer send game invites from the account:
    /// its question's id, and its application's id and name. The item asked
    /// about is empty.
    GameInvites {
        id: u64,
        application: String,
        name: String,
    },
    /// Let an Activity be authorized with the account. The item asked about
    /// is empty.
    Activity(ActivityConsent),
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

    /// Whether this account may unpin `item` from the pins on screen: a
    /// Discord message they list, in a DM, or in a channel where it may pin
    /// messages, while Discord takes it.
    pub fn unpins(&self, item: &str) -> bool {
        let Some(pins) = self.state.pins.as_ref() else {
            return false;
        };
        let listed = matches!(&pins.messages, Some(Ok(pinned))
            if pinned.iter().any(|message| message.item == item && !message.deleted));
        let direct = self
            .state
            .rooms
            .iter()
            .any(|room| room.id == pins.room && room.direct);
        listed
            && (self.state.preview
                || Network::of(&pins.room) == Network::Discord
                    && self.state.discord_online
                    && (direct || self.may(&pins.room, Permission::PinMessages)))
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
            MessageAsk::Unpin => self.unpins(&item),
            MessageAsk::UseCommand(_) | MessageAsk::BotCommand(_) => self
                .state
                .selected
                .as_deref()
                .is_some_and(|room| self.state.can_write_in(room)),
            // Only the program asks (`rpc_ask`), or the Activity
            // (`ask_activity_consent`).
            MessageAsk::GameInvites { .. } | MessageAsk::Activity(_) => false,
        };
        if may {
            self.state.asked = Some(Asked { item, ask });
        }
        vec![]
    }

    /// Asks whether an Activity may be authorized, the window coming
    /// forward; over another dialog it's refused, never put in its place.
    pub(super) fn ask_activity_consent(&mut self, consent: ActivityConsent) -> Vec<Effect> {
        if self.state.dialog_open() || !self.state.discord_online {
            crate::discord::answer_activity(consent.id, None);
            return vec![];
        }
        self.state.asked = Some(Asked {
            item: String::new(),
            ask: MessageAsk::Activity(consent),
        });
        vec![Effect::ShowWindow(None)]
    }

    /// Takes an Activity's question back, unanswered: the one of this id,
    /// or with none whichever shows.
    pub(super) fn withdraw_activity(&mut self, id: Option<u64>) -> Vec<Effect> {
        let shown = matches!(
            self.state.asked.as_ref().map(|asked| &asked.ask),
            Some(MessageAsk::Activity(consent)) if id.is_none_or(|id| id == consent.id)
        );
        if shown {
            self.forget_asked();
        }
        vec![]
    }

    /// Lets the question go without an answer; an Activity's waits for one,
    /// and a program's about invites, so they hear that none comes.
    pub(super) fn forget_asked(&mut self) {
        match self.state.asked.take().map(|asked| asked.ask) {
            Some(MessageAsk::Activity(consent)) => {
                crate::discord::answer_activity(consent.id, None);
            }
            Some(MessageAsk::GameInvites { id, .. }) => self.invites_unanswered.push(id),
            _ => {}
        }
    }

    /// Tells the programs whose question went away that no answer comes.
    pub(super) fn refuse_unanswered(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.invites_unanswered)
            .into_iter()
            .map(|id| {
                let why = "The invites weren't answered in BACKCORD".to_owned();
                super::oauth::rpc_answer(id, Err(why))
            })
            .collect()
    }

    /// The question's answer: what it asked done, or nothing.
    pub(super) fn answer_about_message(&mut self, yes: bool) -> Vec<Effect> {
        let Some(Asked { item, ask }) = self.state.asked.take() else {
            return vec![];
        };
        if let MessageAsk::Activity(consent) = &ask {
            crate::discord::answer_activity(consent.id, Some(yes));
            return vec![];
        }
        if let MessageAsk::GameInvites {
            id, application, ..
        } = &ask
        {
            // A no is an answer too: the program hears it.
            crate::discord::answer_inviter(application, yes);
            let answer = if yes {
                Ok(String::new())
            } else {
                Err("The invites weren't allowed in BACKCORD".to_owned())
            };
            return vec![super::oauth::rpc_answer(*id, answer)];
        }
        if yes {
            self.act_on_message(item, ask)
        } else {
            vec![]
        }
    }

    /// Does what `ask` names to `item` without asking, as Shift on the
    /// embeds' X does.
    pub(super) fn act_on_message(&mut self, item: String, ask: MessageAsk) -> Vec<Effect> {
        if ask == MessageAsk::Unpin {
            return self.unpin(item);
        }
        if let MessageAsk::UseCommand(name) = ask {
            return self.slash_query_action(name);
        }
        if let MessageAsk::BotCommand(command) = ask {
            return self.write_bot_command(command);
        }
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
                MessageAsk::Unpin
                | MessageAsk::UseCommand(_)
                | MessageAsk::BotCommand(_)
                | MessageAsk::GameInvites { .. }
                | MessageAsk::Activity(_) => {}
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
            MessageAsk::Unpin
            | MessageAsk::UseCommand(_)
            | MessageAsk::BotCommand(_)
            | MessageAsk::GameInvites { .. }
            | MessageAsk::Activity(_) => {
                return vec![];
            }
        })]
    }

    /// Unpins `item` from the pins on screen, which stop listing it at
    /// once; a refusal comes back as the room's error, and lists it again.
    fn unpin(&mut self, item: String) -> Vec<Effect> {
        if !self.unpins(&item) {
            return vec![];
        }
        let Some(pins) = self.state.pins.as_mut() else {
            return vec![];
        };
        pins.take_off(&item);
        let room = pins.room.clone();
        if self.state.preview {
            self.update_sample(&room, &item, |message| message.pinned = false);
            return vec![];
        }
        vec![Effect::Backend(Command::Pin {
            room,
            item,
            pinned: false,
        })]
    }
}

/// A text file's preview in its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilePreview {
    Loading,
    /// Its start, and whether the file goes on past it.
    Shown(Arc<str>, bool),
    /// PDF Preview: its first pages, and how many it has.
    Pages(Vec<Arc<crate::chat::Picture>>, usize),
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
        if !crate::chat::preview_limit(&attachment.name)
            .is_some_and(|most| attachment.size.is_none_or(|size| size <= most))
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
