//! Reply Chain, in Plugins: the replies a message answers, one before the
//! other back to the first, and the loaded ones that answer it. Those that
//! aren't loaded are asked of Discord as a linked message is
//! ([`DiscordCommand::LinkedMessage`]), each once the last one came,
//! [`LOOKUPS`] at most until more are asked for. Nothing is asked while no
//! chain shows.

use std::{collections::HashSet, sync::Arc};

use super::*;
use crate::chat::ChatMessage;

/// How many messages are asked for before it waits to be told to go on.
const LOOKUPS: usize = 50;

/// The most replies after the message it's from.
const REPLIES: usize = 100;

/// What's over the first message of a chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainTop {
    /// Nothing: it answers none.
    Start,
    /// The one it answers, by its id, is on its way.
    Loading(String),
    /// More, asked for with [`ReplyChainInput::More`].
    More,
    /// The one it answers was deleted, or can't be seen.
    Gone,
    /// It didn't come; [`ReplyChainInput::More`] asks again.
    Failed,
}

/// The chain shown, in the order it was written.
#[derive(Clone, Debug)]
pub struct ReplyChain {
    /// The conversation it's in.
    pub room: String,
    pub top: ChainTop,
    /// The first message found, down to the one it was opened from.
    pub above: Vec<Arc<ChatMessage>>,
    /// The loaded messages that answer that one, or an answer to it.
    pub below: Vec<Arc<ChatMessage>>,
    /// How many may still be asked for.
    left: usize,
}

impl ReplyChain {
    pub fn messages(&self) -> impl Iterator<Item = &Arc<ChatMessage>> {
        self.above.iter().chain(&self.below)
    }
}

/// What's done with a chain.
#[derive(Clone, Debug)]
pub enum ReplyChainInput {
    /// Shows the one of the open conversation's message with this item.
    Open(String),
    /// Goes on past where it stopped.
    More,
    Close,
}

/// The item of the message `message` answers; `Some(None)` for one gone.
fn answered(message: &ChatMessage) -> Option<Option<&str>> {
    message.reply.as_ref().map(|reply| reply.item.as_deref())
}

impl Application {
    pub(super) fn reply_chain_input(&mut self, input: ReplyChainInput) -> Vec<Effect> {
        match input {
            ReplyChainInput::Open(item) => {
                let Some(room) = self.state.selected.clone() else {
                    return vec![];
                };
                let mut messages = self.state.messages.iter();
                let Some(from) = messages.find(|message| message.item == item).cloned() else {
                    return vec![];
                };
                self.state.reply_chain = Some(ReplyChain {
                    room,
                    top: ChainTop::More,
                    above: vec![from],
                    below: Vec::new(),
                    left: LOOKUPS,
                });
                self.follow_reply_chain();
                self.climb_chain()
            }
            ReplyChainInput::More => {
                match &mut self.state.reply_chain {
                    Some(chain) if matches!(chain.top, ChainTop::More | ChainTop::Failed) => {
                        chain.left = LOOKUPS;
                    }
                    _ => return vec![],
                }
                self.climb_chain()
            }
            ReplyChainInput::Close => {
                self.state.reply_chain = None;
                vec![]
            }
        }
    }

    /// Goes back from the chain's first message: through those loaded at
    /// once, and asks for the first that isn't.
    fn climb_chain(&mut self) -> Vec<Effect> {
        let Some(mut chain) = self.state.reply_chain.take() else {
            return vec![];
        };
        let mut effects = Vec::new();
        chain.top = loop {
            let Some(before) = chain.above.first().and_then(|first| answered(first)) else {
                break ChainTop::Start;
            };
            let Some(item) = before.map(str::to_owned) else {
                break ChainTop::Gone;
            };
            // A chain can't come back to itself, whatever Discord says.
            if chain.above.iter().any(|message| message.item == item) {
                break ChainTop::Start;
            }
            let mut messages = self.state.messages.iter();
            let loaded = messages.find(|message| message.item == item && !message.deleted);
            if let Some(loaded) = loaded {
                chain.above.insert(0, loaded.clone());
                continue;
            }
            if self.state.preview || !self.state.discord_online {
                break ChainTop::Failed;
            }
            if chain.left == 0 {
                break ChainTop::More;
            }
            chain.left -= 1;
            let id = item.strip_prefix("d:").unwrap_or(&item);
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::LinkedMessage {
                    room: chain.room.clone(),
                    id: id.to_owned(),
                },
            )));
            break ChainTop::Loading(id.to_owned());
        };
        self.state.reply_chain = Some(chain);
        effects
    }

    /// What came of asking for the message `id`, for the chain that waits
    /// for it; again with its pictures.
    pub(super) fn chain_message(
        &mut self,
        id: &str,
        result: &Result<Option<Box<ChatMessage>>, String>,
    ) -> Vec<Effect> {
        let Some(chain) = &mut self.state.reply_chain else {
            return vec![];
        };
        let awaited = matches!(&chain.top, ChainTop::Loading(wanted) if wanted == id);
        match result {
            Ok(Some(message)) => {
                let message = Arc::new(ChatMessage::clone(message));
                if awaited {
                    chain.above.insert(0, message);
                    return self.climb_chain();
                }
                let mut shown = chain.above.iter_mut();
                if let Some(shown) = shown.find(|shown| shown.item == message.item) {
                    *shown = message;
                }
            }
            Ok(None) if awaited => chain.top = ChainTop::Gone,
            Err(_) if awaited => chain.top = ChainTop::Failed,
            Ok(None) | Err(_) => {}
        }
        vec![]
    }

    /// The conversation's messages changed: those of the chain show as they
    /// are now, and new answers join it.
    pub(super) fn follow_reply_chain(&mut self) {
        let Some(chain) = &mut self.state.reply_chain else {
            return;
        };
        if self.state.selected.as_ref() != Some(&chain.room) {
            return;
        }
        let messages = &self.state.messages;
        for shown in &mut chain.above {
            let mut now = messages.iter();
            if let Some(now) = now.find(|now| now.item == shown.item && !now.deleted) {
                *shown = now.clone();
            }
        }
        let Some(from) = chain.above.last() else {
            return;
        };
        let mut answered_to: HashSet<&str> = HashSet::from([from.item.as_str()]);
        let mut below = Vec::new();
        for message in messages.iter() {
            if below.len() < REPLIES
                && !message.deleted
                && answered(message)
                    .flatten()
                    .is_some_and(|item| answered_to.contains(item))
            {
                answered_to.insert(&message.item);
                below.push(message.clone());
            }
        }
        chain.below = below;
    }

    /// No answer can come any more: it's asked for again with a click.
    pub(super) fn reply_chain_stopped(&mut self) {
        if let Some(chain) = &mut self.state.reply_chain
            && matches!(chain.top, ChainTop::Loading(_))
        {
            chain.top = ChainTop::Failed;
        }
    }
}
