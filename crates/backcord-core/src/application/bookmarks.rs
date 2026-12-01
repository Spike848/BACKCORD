//! Bookmarks, as Discord's client has them: Bookmark Message in a
//! message's menu, the inbox's Bookmarks listing those saved, the newest
//! first, and Remove Bookmark there or in the menu. Discord keeps them for
//! the account; they're fetched once Discord connects, so the menu knows
//! which messages are bookmarked, and again as the inbox's Bookmarks opens.
//! See "Bookmarks" in docs/discord/messages.md.

use super::*;
use crate::chat::Bookmark;

/// The account's bookmarks, as Discord last gave them, with this
/// device's changes since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmarks {
    /// The newest bookmarked first.
    pub list: Vec<Bookmark>,
    /// Asked for, and not come yet.
    pub loading: bool,
    pub error: Option<String>,
    /// Fetched since Discord connected, or being fetched.
    asked: bool,
}

impl AppState {
    /// Whether the message `item` is bookmarked.
    pub fn bookmarked(&self, item: &str) -> bool {
        self.bookmarks
            .list
            .iter()
            .any(|bookmark| bookmark.item == item)
    }

    /// Whether a message's menu offers Bookmark Message: a sent message in
    /// a Discord channel or DM, as Discord's client offers it.
    pub fn bookmarks_message(&self, item: &str) -> bool {
        self.message_link(item).is_some()
    }
}

impl Application {
    /// Fetches the bookmarks the first time Discord is connected, so a
    /// message's menu knows whether it's bookmarked.
    pub(super) fn ask_bookmarks(&mut self) -> Option<Effect> {
        if self.state.bookmarks.asked || !self.state.discord_online || self.state.preview {
            return None;
        }
        self.load_bookmarks().pop()
    }

    /// Asks Discord for the bookmarks, as the inbox's Bookmarks opens.
    pub(super) fn load_bookmarks(&mut self) -> Vec<Effect> {
        let bookmarks = &mut self.state.bookmarks;
        bookmarks.asked = true;
        if self.state.preview {
            return vec![];
        }
        bookmarks.loading = true;
        bookmarks.error = None;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Bookmarks))]
    }

    /// Bookmarks the message `item`, or takes its bookmark away: at once
    /// here, and undone if Discord says no. A bookmark the inbox lists
    /// knows its room, even with the message no longer there.
    pub(super) fn bookmark(&mut self, item: String, saved: bool) -> Vec<Effect> {
        let listed = self
            .state
            .bookmarks
            .list
            .iter()
            .position(|bookmark| bookmark.item == item);
        let room = match listed {
            Some(at) => self.state.bookmarks.list[at].room.clone(),
            None if saved && self.state.bookmarks_message(&item) => {
                match self.state.room_of(&item) {
                    Some(room) => room.clone(),
                    None => return vec![],
                }
            }
            None => return vec![],
        };
        match (saved, listed) {
            (true, None) => {
                let message = self
                    .state
                    .message(&item)
                    .map(|message| inbox_line(&room, message));
                self.state.bookmarks.list.insert(
                    0,
                    Bookmark {
                        room: room.clone(),
                        item: item.clone(),
                        saved_at: crate::clock::now_ms(),
                        message,
                    },
                );
            }
            (false, Some(at)) => {
                self.state.bookmarks.list.remove(at);
            }
            _ => return vec![],
        }
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Bookmark { room, item, saved },
        ))]
    }

    /// Discord's bookmarks came, or a bookmark changed, or didn't.
    pub(super) fn bookmarks_event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Bookmarks(result) => {
                let bookmarks = &mut self.state.bookmarks;
                bookmarks.loading = false;
                match result {
                    Ok(list) => {
                        bookmarks.list = list;
                        bookmarks.error = None;
                    }
                    Err(error) => bookmarks.error = Some(error),
                }
                vec![]
            }
            Event::Bookmarked {
                item,
                saved,
                result: Err(_),
            } => {
                self.state.notice = Some(if saved {
                    "Couldn't bookmark the message. Try again.".into()
                } else {
                    "Couldn't remove the bookmark. Try again.".into()
                });
                // What Discord keeps, as it is: `item`'s bookmark and any other.
                tracing::debug!(item, saved, "the bookmark didn't change");
                self.load_bookmarks()
            }
            _ => vec![],
        }
    }
}

/// A message of the timeline as the inbox shows it.
fn inbox_line(room: &str, message: &ChatMessage) -> chat::InboxMessage {
    chat::InboxMessage {
        id: message
            .item
            .strip_prefix("d:")
            .unwrap_or(&message.item)
            .to_owned(),
        room: room.to_owned(),
        author: message.author.clone(),
        author_id: message.sender.clone(),
        avatar: message.avatar.clone(),
        at: message.timestamp * 1000,
        text: message.body.clone(),
        picture: None,
        files: message.attachments.len(),
    }
}
