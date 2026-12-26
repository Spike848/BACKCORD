//! Messages of blocked and hidden people, kept aside from the timeline shown.

use super::*;

impl Application {
    /// The timeline shown filtered again, from the whole one kept aside
    /// while it's the one shown.
    pub(super) fn refilter_blocked(&mut self) {
        let all = match self.with_blocked.take() {
            Some((all, shown)) if Arc::ptr_eq(&shown, &self.state.messages) => all,
            _ => self.state.messages.clone(),
        };
        self.state.messages = self.without_blocked(all);
        // The thread beside is filtered again the same way.
        let Some(aside) = &self.state.aside else {
            return;
        };
        let all = match self.aside_with_hidden.take() {
            Some((all, shown)) if Arc::ptr_eq(&shown, &aside.messages) => all,
            _ => aside.messages.clone(),
        };
        let shown = self.without_hidden_beside(all);
        if let Some(aside) = &mut self.state.aside {
            aside.messages = shown;
        }
    }

    /// `messages` as the thread beside shows them: without what
    /// [`Self::hidden_messages`] leaves out. The whole timeline is kept
    /// then, sharing its messages, to show them again.
    pub(super) fn without_hidden_beside(&mut self, messages: TimelineArc) -> TimelineArc {
        let shown: Option<TimelineArc> = self
            .hidden_messages()
            .filter(|hidden| messages.iter().any(|message| hidden(message)))
            .map(|hidden| {
                let shown = messages.iter().filter(|message| !hidden(message));
                Arc::new(shown.cloned().collect())
            });
        let Some(shown) = shown else {
            self.aside_with_hidden = None;
            return messages;
        };
        self.aside_with_hidden = Some((messages, shown.clone()));
        shown
    }

    /// Which messages a timeline, or the thread beside, leaves out: those
    /// from people this account blocked while they're hidden, those Hide
    /// Messages hid until BACKCORD closes, and others' that Block Keywords
    /// or Client Side Block hides. None while nothing is hidden.
    fn hidden_messages(&self) -> Option<impl Fn(&ChatMessage) -> bool + use<>> {
        let words = crate::extras::blocks_any() || crate::extras::hides_anyone();
        let hide_blocked = self.state.hide_blocked;
        let items = crate::extras::hidden_items() > 0;
        (hide_blocked || items || words).then_some(move |message: &ChatMessage| {
            (hide_blocked && message.blocked)
                || (items && crate::extras::hides_item(&message.item))
                || (words
                    && !message.own
                    && (crate::extras::blocks_text(&message.body)
                        || crate::extras::hides_person(&message.sender)))
        })
    }

    /// `messages` as the timeline shows them: without those from people
    /// this account blocked when they're hidden. The whole timeline is kept
    /// aside then, sharing its messages, to show them again.
    pub(super) fn without_blocked(&mut self, messages: TimelineArc) -> TimelineArc {
        // Fake Messages, in Plugins: what shows only here, among them.
        let room = self.state.selected.clone();
        // Each message checked once: its words are lowercased to look.
        let hides: Vec<bool> = self.hidden_messages().map_or_else(Vec::new, |hidden| {
            messages.iter().map(|message| hidden(message)).collect()
        });
        if !hides.contains(&true) {
            return match crate::image_extras::with_fakes(room.as_deref(), &messages) {
                Some(faked) => {
                    self.with_blocked = Some((messages, faked.clone()));
                    faked
                }
                None => {
                    self.with_blocked = None;
                    messages
                }
            };
        }
        let shown: TimelineArc = Arc::new(
            messages
                .iter()
                .zip(&hides)
                .filter(|(_, hides)| !**hides)
                .map(|(message, _)| message.clone())
                .collect(),
        );
        let shown = crate::image_extras::with_fakes(room.as_deref(), &shown).unwrap_or(shown);
        self.with_blocked = Some((messages, shown.clone()));
        shown
    }
}
