//! Messages only this account sees, which an app sent as its answer
//! (EPHEMERAL, `1 << 6`): "Only you can see this · Dismiss message".
//! Dismissing one asks Discord nothing, as there's no endpoint for it: the
//! channel lets go of it, and none is ever kept on disk
//! (`discord_text/open_channel.rs`).

use super::*;

/// The message flag of an answer only this account sees.
const EPHEMERAL: u64 = 1 << 6;

impl AppState {
    /// Whether the room on screen, the selected one or the thread beside
    /// it, still shows a message Message Logger kept after its deletion.
    pub fn shows_deleted(&self, room: &str) -> bool {
        let messages = if self.selected.as_deref() == Some(room) {
            &self.messages
        } else {
            match &self.aside {
                Some(aside) if aside.room == room => &aside.messages,
                _ => return false,
            }
        };
        messages.iter().any(|message| message.deleted)
    }
}

impl Application {
    /// [`Action::DismissEphemeral`]: hides the ephemeral message `item`.
    pub(super) fn dismiss_ephemeral(&self, item: String) -> Vec<Effect> {
        if self.state.preview
            || !self
                .state
                .message(&item)
                // Message Logger's deleted ones go the same way.
                .is_some_and(|message| message.flags & EPHEMERAL != 0 || message.deleted)
        {
            return vec![];
        }
        let Some(room) = self.state.room_of(&item).cloned() else {
            return vec![];
        };
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::DismissEphemeral { room, item },
        ))]
    }

    /// [`Action::DismissDeleted`]: takes the deleted messages Message
    /// Logger kept out of `room`'s chat, as Remove from chat does one.
    pub(super) fn dismiss_deleted(&self, room: String) -> Vec<Effect> {
        if self.state.preview || !self.state.shows_deleted(&room) {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::DismissDeleted { room },
        ))]
    }
}
