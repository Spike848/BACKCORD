//! What closed a moment ago, kept to show at once if it opens again while
//! Discord is asked for it anew: the inbox tab left, the pins of the last few
//! conversations, and one forum's cards. None of it is an answer: Discord's
//! takes its place, or its refusal. It goes with the account, as it signs out
//! and under App Lock ([`Application::forget_put_aside`]).

use super::*;

/// Of how many conversations the pins are kept, and how many of each: as
/// many as show before Show more.
const PINS_ROOMS: usize = 3;
const PINS_EACH: usize = 50;

#[derive(Default)]
pub(super) struct PutAside {
    /// The inbox's Mentions, with the filters they were asked with, while
    /// its Unreads show, and the other way round.
    pub(super) mentions: Option<(chat::MentionFilter, Vec<chat::InboxMessage>)>,
    pub(super) unreads: Vec<chat::InboxMessage>,
    /// The pins of the conversations they were last looked at in, by room,
    /// the latest last.
    pins: Vec<(String, Vec<ChatMessage>)>,
    /// The room whose pins on screen are those kept, until Discord answers.
    pub(super) pins_waiting: Option<String>,
    /// The forum closed last.
    pub(super) forum: Option<forum::ForumView>,
}

/// A message found as it first shows, before its pictures come: kept ones
/// hold none, and they come from the previews' own cache again.
pub(super) fn without_pictures(mut message: ChatMessage) -> ChatMessage {
    for file in &mut message.attachments {
        file.preview = None;
        file.preview_failed = false;
    }
    message
}

impl PutAside {
    fn keep_pins(&mut self, room: String, mut pinned: Vec<ChatMessage>) {
        self.pins.retain(|(known, _)| *known != room);
        pinned.truncate(PINS_EACH);
        if pinned.is_empty() {
            return;
        }
        let pinned = pinned.into_iter().map(without_pictures).collect();
        self.pins.push((room, pinned));
        if self.pins.len() > PINS_ROOMS {
            self.pins.remove(0);
        }
    }

    /// Discord refused `room`'s pins: those kept don't show either.
    pub(super) fn forget_pins(&mut self, room: &str) {
        self.pins.retain(|(known, _)| known != room);
    }

    /// The pins kept of `room`, to show until Discord's come.
    pub(super) fn pins_of(&self, room: &str) -> Option<Vec<ChatMessage>> {
        let (_, pinned) = self.pins.iter().find(|(known, _)| known == room)?;
        Some(pinned.clone())
    }
}

impl Application {
    /// Closes the pins, keeping those listed for the next time they open.
    pub(super) fn close_pins(&mut self) {
        self.put_aside.pins_waiting = None;
        if let Some(Pins {
            room,
            messages: Some(Ok(pinned)),
            ..
        }) = self.state.pins.take()
        {
            self.put_aside.keep_pins(room, pinned);
        }
    }

    /// Lets go of all that's kept to show at once: the account goes, or
    /// App Lock shuts.
    pub fn forget_put_aside(&mut self) {
        self.put_aside = PutAside::default();
        if let Some(search) = &mut self.state.search {
            search.forget_seen();
        }
        if let Some(settings) = &mut self.state.server_settings {
            settings.forget_kept();
        }
    }
}
