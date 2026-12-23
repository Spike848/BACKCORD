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
                self.state.for_you_removed.push(id.clone());
                DiscordCommand::RemoveForYou(id)
            }
        };
        vec![Effect::Backend(Command::Discord(command))]
    }

    pub(super) fn for_you_came(&mut self, result: Result<Vec<ForYou>, String>) {
        let removed = std::mem::take(&mut self.state.for_you_removed);
        let known = &self.state.for_you.value;
        let result = result.map(|mut items| {
            items.retain(|item| !removed.contains(&item.id));
            for item in &mut items {
                item.read |= known
                    .iter()
                    .flatten()
                    .any(|old| old.read && old.id == item.id);
            }
            items
        });
        self.state.for_you.finish(result);
    }
}
