//! The inbox's For You, as Discord's notification center keeps it: asked
//! for each time its tab opens, an item marked read as it's clicked, or
//! taken away. See "For You" in docs/discord/messages.md.

use super::*;
use crate::chat::ForYou;

/// Input of the inbox's For You.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForYouInput {
    Load,
    /// An item, by its id, was clicked.
    Read(String),
    /// Take an item away, here and on Discord.
    Remove(String),
}

impl Application {
    pub(super) fn for_you_input(&mut self, input: ForYouInput) -> Vec<Effect> {
        let preview = self.state.preview;
        let shown = &mut self.state.for_you;
        let command = match input {
            ForYouInput::Load if preview => {
                shown.value.get_or_insert_with(Vec::new);
                return vec![];
            }
            ForYouInput::Load => {
                if !shown.start() {
                    return vec![];
                }
                DiscordCommand::ForYou
            }
            ForYouInput::Read(id) => {
                let item = shown.value.iter_mut().flatten().find(|item| item.id == id);
                let Some(item) = item.filter(|item| !item.read) else {
                    return vec![];
                };
                item.read = true;
                DiscordCommand::ReadForYou(id)
            }
            ForYouInput::Remove(id) => {
                let Some(items) = &mut shown.value else {
                    return vec![];
                };
                let before = items.len();
                items.retain(|item| item.id != id);
                if items.len() == before {
                    return vec![];
                }
                DiscordCommand::RemoveForYou(id)
            }
        };
        vec![Effect::Backend(Command::Discord(command))]
    }

    pub(super) fn for_you_came(&mut self, result: Result<Vec<ForYou>, String>) {
        self.state.for_you.finish(result);
    }
}
