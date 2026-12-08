//! Who Reacted, from Plugins: the avatars of the first few who reacted,
//! inside each reaction's chip. The window asks for the messages it shows
//! (`Action::WantReactionFaces`); each reaction is asked of Discord once
//! per count, so a reaction added or taken away asks again.

use super::*;
use crate::chat::Reactor;

/// How many people a reaction's chip asks for: told apart from the
/// tooltip's and the Reactions window's pages by it.
pub const FACE_PEOPLE: u32 = 4;
/// How many reactions' faces are kept before they're all forgotten.
const KEPT_FACES: usize = 2_000;

/// The faces of one reaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReactionFaces {
    /// How many had reacted when they were asked for.
    count: usize,
    /// Who came, or `None` while they're on their way or didn't come.
    pub people: Option<Vec<Reactor>>,
}

impl AppState {
    /// The people who came for `item`'s reaction `key`, the latest asked.
    pub fn reaction_faces(&self, item: &str, key: &str) -> Option<&[Reactor]> {
        self.reaction_faces
            .get(&(item.to_owned(), key.to_owned()))?
            .people
            .as_deref()
    }

    /// Whether `item`'s reactions all have their faces asked for at their
    /// counts now.
    pub fn faces_asked(&self, item: &str) -> bool {
        self.message(item).is_none_or(|message| {
            message.reactions.iter().all(|reaction| {
                reaction.count == 0
                    || self
                        .reaction_faces
                        .get(&(item.to_owned(), reaction.key.clone()))
                        .is_some_and(|faces| faces.count == reaction.count)
            })
        })
    }
}

impl Application {
    /// Asks for the faces of the reactions of `items` that don't have them
    /// at their counts now.
    pub(super) fn want_reaction_faces(&mut self, items: Vec<String>) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        let mut effects = Vec::new();
        for item in items {
            let Some(room) = self.state.room_of(&item).cloned() else {
                continue;
            };
            let Some(reactions) = self.state.message(&item).map(|message| {
                message
                    .reactions
                    .iter()
                    .filter(|reaction| reaction.count > 0)
                    .map(|reaction| (reaction.key.clone(), reaction.count))
                    .collect::<Vec<_>>()
            }) else {
                continue;
            };
            for (key, count) in reactions {
                let at = (item.clone(), key.clone());
                if self
                    .state
                    .reaction_faces
                    .get(&at)
                    .is_some_and(|faces| faces.count == count)
                {
                    continue;
                }
                if self.state.reaction_faces.len() >= KEPT_FACES {
                    self.state.reaction_faces.clear();
                }
                // What came for the count before shows until the new come.
                let people = self
                    .state
                    .reaction_faces
                    .remove(&at)
                    .and_then(|faces| faces.people);
                self.state
                    .reaction_faces
                    .insert(at, ReactionFaces { count, people });
                effects.push(Effect::Backend(Command::Reactors {
                    room: room.clone(),
                    item: item.clone(),
                    key,
                    after: None,
                    limit: FACE_PEOPLE,
                }));
            }
        }
        effects
    }

    /// The faces of a reaction came, or didn't.
    pub(super) fn faces_came(
        &mut self,
        item: &str,
        key: &str,
        result: Result<&Vec<Reactor>, &String>,
    ) {
        if let Some(faces) = self
            .state
            .reaction_faces
            .get_mut(&(item.to_owned(), key.to_owned()))
        {
            // One that didn't come is asked again as the count next changes.
            if let Ok(people) = result {
                faces.people = Some(people.iter().take(FACE_PEOPLE as usize).cloned().collect());
            }
        }
    }
}
