//! The cards under messages for the Discord links their text has: an
//! invite's server ([`InviteCard`], in `join.rs`), a server's scheduled
//! event ([`EventCard`]), a quest ([`QuestCard`]) and a linked message ([`MessageCard`]), as
//! Vencord's MessageLinkEmbeds shows one. Each is looked up once, as a
//! message linking to it first shows, and kept by its invite's code or its
//! event's or message's id.

use super::*;
use crate::{
    chat::EventPreview,
    discord::{EventLink, MessageLink},
};

/// The card under a message for a Discord message it links to, by the
/// linked message's id in [`AppState::message_cards`].
#[derive(Clone, Debug, PartialEq)]
pub enum MessageCard {
    /// Asked of Discord, which hasn't answered yet.
    Loading,
    /// The message, as a pinned message or a search's result shows it.
    Found(Arc<ChatMessage>),
    /// Gone, or in a channel this account can't read.
    Unavailable,
}

/// The card under a message for a scheduled event it links to, by the
/// event's id in [`AppState::event_cards`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventCard {
    /// Asked of Discord, which hasn't answered yet.
    Loading,
    Found {
        preview: Box<EventPreview>,
        /// Changing whether this account is interested.
        marking: bool,
    },
    /// Gone, or in a server this account isn't in.
    Unavailable,
}

/// The card under a message for a quest it links to that this account's own
/// list doesn't have, by the quest's id in [`AppState::quest_cards`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestCard {
    /// Asked of Discord, which hasn't answered yet.
    Loading,
    Found(Box<crate::quests::Quest>),
    /// Discord doesn't know it.
    Unavailable,
}

impl AppState {
    /// The quest a message links to, as this account's list has it, with
    /// its progress, else as it was looked up.
    pub fn linked_quest(&self, id: &str) -> Option<&crate::quests::Quest> {
        self.quests
            .quest(id)
            .or_else(|| match self.quest_cards.get(id)? {
                QuestCard::Found(quest) => Some(quest.as_ref()),
                QuestCard::Loading | QuestCard::Unavailable => None,
            })
    }
}

/// How many cards of each kind are kept before those not loading go.
const CARDS_KEPT: usize = 300;

impl Application {
    /// Looks up what the links of the messages on screen lead to, each
    /// once whatever shows it later: the invites' servers (see
    /// [`AppState::invite_cards`]), the scheduled events (see
    /// [`AppState::event_cards`]) and, unless they're hidden, the
    /// messages (see [`AppState::message_cards`]). A linked message already
    /// in the timeline or the thread beside is taken from there. Like the
    /// pictures on screen, the timeline is gone through only when it, or
    /// what shows of it, changed, and the thread beside when it changed.
    pub(super) fn request_link_cards(&mut self) -> Vec<Effect> {
        if !self.state.discord_online || self.state.preview {
            return vec![];
        }
        // Cards none shows any more go past a few hundred, so a long session
        // doesn't keep every linked message (and its pictures) it saw; those
        // on screen are asked again.
        if self.state.message_cards.len() > CARDS_KEPT
            || self.state.invite_cards.len() > CARDS_KEPT
            || self.state.event_cards.len() > CARDS_KEPT
            || self.state.quest_cards.len() > CARDS_KEPT
        {
            self.state
                .message_cards
                .retain(|_, card| *card == MessageCard::Loading);
            self.state
                .invite_cards
                .retain(|_, card| matches!(card, InviteCard::Loading));
            self.state
                .event_cards
                .retain(|_, card| matches!(card, EventCard::Loading));
            self.state
                .quest_cards
                .retain(|_, card| matches!(card, QuestCard::Loading));
            self.carded_timeline = Arc::new(Vec::new());
            self.carded_aside = Arc::new(Vec::new());
        }
        let state = &self.state;
        let timeline = if Arc::ptr_eq(&self.carded_timeline, &state.messages) {
            &[][..]
        } else {
            visible_range(&state.messages, &self.visible_messages)
                .map_or(&[][..], |range| &state.messages[range])
        };
        let aside = state
            .aside
            .as_ref()
            .filter(|aside| !Arc::ptr_eq(&self.carded_aside, &aside.messages));
        let linking: Vec<&Arc<ChatMessage>> = timeline
            .iter()
            .chain(aside.into_iter().flat_map(|aside| aside.messages.iter()))
            .filter(|message| message.notice.is_none())
            .collect();
        let codes: Vec<String> = linking
            .iter()
            .flat_map(|message| discord::invite_codes(&message.body))
            .collect();
        let scheduled: Vec<EventLink> = linking
            .iter()
            .flat_map(|message| discord::event_links(&message.body))
            .collect();
        let quests: Vec<String> = linking
            .iter()
            .flat_map(|message| discord::quest_links(&message.body))
            .collect();
        let links: Vec<MessageLink> = if state.hide_message_links {
            Vec::new()
        } else {
            linking
                .iter()
                .flat_map(|message| discord::message_links(&message.body))
                .collect()
        };
        self.carded_timeline = self.state.messages.clone();
        if let Some(aside) = &self.state.aside {
            self.carded_aside = aside.messages.clone();
        }
        let mut effects = Vec::new();
        for code in codes {
            if self.state.invite_cards.contains_key(&code) {
                continue;
            }
            self.state
                .invite_cards
                .insert(code.clone(), InviteCard::Loading);
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::ResolveInvite { code, typed: None },
            )));
        }
        for link in scheduled {
            if self.state.event_cards.contains_key(&link.event) {
                continue;
            }
            self.state
                .event_cards
                .insert(link.event.clone(), EventCard::Loading);
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::ResolveEvent {
                    guild: link.guild,
                    event: link.event,
                },
            )));
        }
        for quest in quests {
            // One this account's list has needs no asking.
            if self.state.quests.quest(&quest).is_some()
                || self.state.quest_cards.contains_key(&quest)
            {
                continue;
            }
            self.state
                .quest_cards
                .insert(quest.clone(), QuestCard::Loading);
            effects.push(Effect::Backend(Command::Discord(DiscordCommand::Quests(
                crate::quests::QuestAsk::Linked(quest),
            ))));
        }
        for link in links {
            if self.state.message_cards.contains_key(&link.message) {
                continue;
            }
            let room = link.room();
            if let Some(loaded) = self.state.loaded_message(&room, &link.message) {
                self.state
                    .message_cards
                    .insert(link.message, MessageCard::Found(loaded));
                continue;
            }
            self.state
                .message_cards
                .insert(link.message.clone(), MessageCard::Loading);
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::LinkedMessage {
                    room,
                    id: link.message,
                },
            )));
        }
        effects
    }

    /// No answer can come any more: the links being looked up are asked
    /// about again once back, and an event's Interested can be pressed again.
    pub(super) fn link_cards_stopped(&mut self) {
        self.reply_chain_stopped();
        let state = &mut self.state;
        state
            .message_cards
            .retain(|_, card| *card != MessageCard::Loading);
        state
            .invite_cards
            .retain(|_, card| !matches!(card, InviteCard::Loading));
        state
            .event_cards
            .retain(|_, card| !matches!(card, EventCard::Loading));
        state
            .quest_cards
            .retain(|_, card| !matches!(card, QuestCard::Loading));
        for card in state.event_cards.values_mut() {
            if let EventCard::Found { marking, .. } = card {
                *marking = false;
            }
        }
        self.carded_timeline = Arc::new(Vec::new());
        self.carded_aside = Arc::new(Vec::new());
    }

    /// What came of looking up a linked message: its card shows it, or
    /// that it isn't there.
    pub(super) fn linked_message(
        &mut self,
        id: &str,
        result: Result<Option<Box<ChatMessage>>, String>,
    ) {
        let Some(card) = self.state.message_cards.get_mut(id) else {
            return;
        };
        *card = match result {
            Ok(Some(message)) => MessageCard::Found(Arc::from(message)),
            // Asked again as it shows again, once Discord can answer.
            Err(error) if error.starts_with(crate::chat::PASSING) => {
                self.state.message_cards.remove(id);
                return;
            }
            Ok(None) | Err(_) => MessageCard::Unavailable,
        };
    }

    /// What came of looking up a quest a message links to.
    pub(super) fn quest_card_resolved(
        &mut self,
        quest: &str,
        result: Result<Box<crate::quests::Quest>, String>,
    ) {
        let Some(card) = self.state.quest_cards.get_mut(quest) else {
            return;
        };
        *card = match result {
            Ok(found) => QuestCard::Found(found),
            // Asked again as it shows again, once Discord can answer.
            Err(error) if error.starts_with(crate::chat::PASSING) => {
                self.state.quest_cards.remove(quest);
                return;
            }
            Err(_) => QuestCard::Unavailable,
        };
    }

    /// What came of looking up a scheduled event, for its card, whichever
    /// asked.
    pub(super) fn event_card_resolved(
        &mut self,
        event: &str,
        result: &Result<EventPreview, String>,
    ) {
        let Some(card) = self.state.event_cards.get_mut(event) else {
            return;
        };
        *card = match result {
            Ok(preview) => EventCard::Found {
                preview: Box::new(preview.clone()),
                marking: false,
            },
            // Asked again as it shows again, once Discord can answer.
            Err(error) if error.starts_with(crate::chat::PASSING) => {
                self.state.event_cards.remove(event);
                return;
            }
            Err(_) => EventCard::Unavailable,
        };
    }

    /// Interested on an event's card: marks this account interested in it,
    /// or no longer, while the event isn't over.
    pub(super) fn toggle_card_interest(&mut self, event: &str) -> Vec<Effect> {
        let Some(EventCard::Found { preview, marking }) = self.state.event_cards.get_mut(event)
        else {
            return vec![];
        };
        if *marking || preview.over || self.state.preview || !self.state.discord_online {
            return vec![];
        }
        *marking = true;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SetEventInterest {
                interested: !preview.interested,
                preview: preview.clone(),
            },
        ))]
    }

    /// How marking interest in an event went, for its card, whichever
    /// asked.
    pub(super) fn card_interest_set(
        &mut self,
        event: &str,
        interested: bool,
        result: &Result<(), String>,
    ) {
        let Some(EventCard::Found { preview, marking }) = self.state.event_cards.get_mut(event)
        else {
            return;
        };
        let asked = std::mem::take(marking);
        match result {
            Ok(()) => preview.set_interested(interested),
            Err(error) if asked => self.state.notice = Some(error.clone()),
            Err(_) => {}
        }
    }

    /// Message link cards show, or go: those on screen are looked up as
    /// they show again.
    pub(super) fn hide_message_links(&mut self, hide: bool) -> Vec<Effect> {
        self.state.hide_message_links = hide;
        if hide {
            return vec![];
        }
        self.carded_timeline = Arc::new(Vec::new());
        self.carded_aside = Arc::new(Vec::new());
        self.request_link_cards()
    }
}

impl AppState {
    /// The Discord message `id` of `room`, when the timeline or the thread
    /// beside has it loaded.
    fn loaded_message(&self, room: &str, id: &str) -> Option<Arc<ChatMessage>> {
        let item = format!("d:{id}");
        let messages = if self.selected.as_deref() == Some(room) {
            &self.messages
        } else {
            &self
                .aside
                .as_ref()
                .filter(|aside| aside.room == room)?
                .messages
        };
        messages
            .iter()
            .find(|message| message.item == item && !message.deleted)
            .cloned()
    }
}
