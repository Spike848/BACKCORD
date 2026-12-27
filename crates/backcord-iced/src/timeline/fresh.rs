//! What just came into the rows on screen, for it to come in moving
//! (`widgets::come::enters`): messages new at the end, and reactions and
//! their counts. Found as the core's messages change, by comparing them
//! with those before; when each was first drawn is kept here, so a row
//! built again goes on from where it was.

use std::{cell::Cell, sync::Arc, time::Instant};

use backcord_core::chat::ChatMessage;

use crate::{
    app::Messages,
    widgets::{come::ENTER, motion::lasts},
};

/// When something was first drawn, empty until then.
pub type Start = Cell<Option<Instant>>;

/// The most messages that come in together: more is a catching up, which
/// shows at once.
const MOST_MESSAGES: usize = 5;
/// The most reactions followed at once.
const MOST_REACTIONS: usize = 32;

/// A reaction given or taken back.
pub struct Changed {
    /// Its message's id, its key, and whether it's the super ones.
    message: String,
    key: String,
    burst: bool,
    /// Nobody had given it before.
    pub new: bool,
    /// Its count went up.
    pub up: bool,
    pub start: Start,
}

#[derive(Default)]
pub struct Fresh {
    /// By id, which a message sent here keeps as Discord takes it in.
    messages: Vec<(String, Start)>,
    reactions: Vec<Changed>,
}

/// Whether what started then is still coming in.
fn coming(start: &Start) -> bool {
    start
        .get()
        .is_none_or(|since| since.elapsed() < lasts(ENTER))
}

impl Fresh {
    /// When the message `id` was first drawn, if it just came.
    pub fn message(&self, id: &str) -> Option<&Start> {
        self.messages
            .iter()
            .find(|(message, _)| message == id)
            .map(|(_, start)| start)
    }

    /// The change to the message `id`'s reaction `key`, if it just changed.
    pub fn reaction(&self, id: &str, key: &str, burst: bool) -> Option<&Changed> {
        self.reactions
            .iter()
            .find(|each| each.message == id && each.key == key && each.burst == burst)
    }

    /// Takes in the messages `new` in place of the same room's `old`: those
    /// after the last one before come in when the list is `at_end`, and the
    /// reactions changed on the rows in `view`.
    pub fn follow(&mut self, old: &Messages, new: &Messages, at_end: bool, view: (usize, usize)) {
        self.messages.retain(|(_, start)| coming(start));
        self.reactions.retain(|each| coming(&each.start));
        if at_end
            && let Some(last) = old.last()
            && let Some(at) = new.iter().rposition(|message| message.id == last.id)
        {
            let came = &new[at + 1..];
            if came.len() <= MOST_MESSAGES {
                for message in came {
                    self.messages.push((message.id.clone(), Start::default()));
                }
            }
        }
        for message in new.iter().take(view.1).skip(view.0) {
            let before = old.iter().rfind(|before| before.id == message.id);
            if let Some(before) = before.filter(|before| !Arc::ptr_eq(before, message)) {
                self.compare(before, message);
            }
        }
    }

    /// Finds the reactions that `now` has otherwise than `before`.
    fn compare(&mut self, before: &ChatMessage, now: &ChatMessage) {
        for reaction in &now.reactions {
            let was = before
                .reactions
                .iter()
                .find(|each| each.key == reaction.key)
                .map_or((0, 0), |each| (each.count, each.burst));
            for (burst, was, count) in [
                (false, was.0, reaction.count),
                (true, was.1, reaction.burst),
            ] {
                if was == count || count == 0 || self.reactions.len() >= MOST_REACTIONS {
                    continue;
                }
                self.reactions.retain(|each| {
                    each.message != now.id || each.key != reaction.key || each.burst != burst
                });
                self.reactions.push(Changed {
                    message: now.id.clone(),
                    key: reaction.key.clone(),
                    burst,
                    new: was == 0,
                    up: count > was,
                    start: Start::default(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use backcord_core::chat::Reaction;

    use super::*;

    fn message(id: &str, reactions: &[(&str, usize)]) -> Arc<ChatMessage> {
        Arc::new(ChatMessage {
            id: id.to_owned(),
            item: format!("e:{id}"),
            reactions: reactions
                .iter()
                .map(|(key, count)| Reaction {
                    key: (*key).to_owned(),
                    count: *count,
                    mine: false,
                    burst: 0,
                    burst_mine: false,
                    burst_colors: Vec::new(),
                })
                .collect(),
            ..ChatMessage::default()
        })
    }

    fn all(ids: &[&str]) -> Messages {
        Arc::new(ids.iter().map(|id| message(id, &[])).collect())
    }

    #[test]
    fn only_messages_new_at_the_end_come_in() {
        let mut fresh = Fresh::default();
        fresh.follow(&all(&["a", "b"]), &all(&["a", "b", "c"]), true, (0, 3));
        assert!(fresh.message("c").is_some() && fresh.message("b").is_none());
        // Sent here, it's the same one as Discord takes it in.
        fresh.message("c").expect("c").set(Some(Instant::now()));
        fresh.follow(&all(&["a", "b", "c"]), &all(&["a", "b", "c"]), true, (0, 3));
        assert!(
            fresh
                .message("c")
                .is_some_and(|start| start.get().is_some())
        );
        // Once in, it's let go of.
        let long_ago = Instant::now().checked_sub(ENTER * 2);
        fresh.message("c").expect("c").set(long_ago);
        fresh.follow(&all(&["c"]), &all(&["c"]), true, (0, 1));
        assert!(fresh.message("c").is_none());

        let mut fresh = Fresh::default();
        // Earlier history, a room opened, someone reading further up, and a
        // catching up.
        fresh.follow(&all(&["c"]), &all(&["a", "b", "c"]), true, (0, 3));
        fresh.follow(&all(&[]), &all(&["a", "b"]), true, (0, 2));
        fresh.follow(&all(&["a"]), &all(&["a", "b"]), false, (0, 2));
        let many = ["a", "1", "2", "3", "4", "5", "6"];
        fresh.follow(&all(&["a"]), &all(&many), true, (0, 7));
        assert!(fresh.messages.is_empty());
    }

    #[test]
    fn a_new_reaction_and_a_changed_count_are_told_apart() {
        let old: Messages = Arc::new(vec![message("a", &[("x", 2), ("y", 3), ("w", 1)])]);
        let new: Messages = Arc::new(vec![message(
            "a",
            &[("x", 1), ("y", 3), ("w", 2), ("z", 1)],
        )]);
        let mut fresh = Fresh::default();
        fresh.follow(&old, &new, true, (0, 0));
        assert!(fresh.reactions.is_empty(), "out of view");
        fresh.follow(&old, &new, true, (0, 1));
        let told = |key| {
            fresh
                .reaction("a", key, false)
                .map(|changed| (changed.new, changed.up))
        };
        assert_eq!(told("x"), Some((false, false)));
        assert_eq!(told("y"), None);
        assert_eq!(told("w"), Some((false, true)));
        assert_eq!(told("z"), Some((true, true)));
        assert!(fresh.reaction("a", "z", true).is_none(), "not a super one");
    }
}
