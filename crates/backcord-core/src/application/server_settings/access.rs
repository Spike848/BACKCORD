//! Access: how people come into the server, the rules a new member agrees
//! to first, and whether the whole server is age-restricted. How they join
//! is only shown: Discord documents no call that changes it.

use crate::chat::{AccessSettings, GuildSettings, RULES_GATE, ServerSettingsChange};

/// The most rules Discord takes, and the most characters in each.
pub const RULES_MOST: usize = 16;
pub const RULE_LIMIT: usize = 300;

/// Something done on Access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerAccessInput {
    /// Turns Server Rules on or off.
    Rules(bool),
    /// Writes a rule, by its place.
    Rule(usize, String),
    /// Adds a rule last, empty or one of the examples.
    Add(String),
    Remove(usize),
    /// Moves a rule from one place to another.
    Move(usize, usize),
    AgeRestricted(bool),
}

/// Access, with its draft.
#[derive(Clone, Debug)]
pub struct AccessPage {
    pub original: AccessSettings,
    pub draft: AccessSettings,
}

/// Rules as Discord's client would send them: trimmed, without the empty
/// ones.
fn kept(rules: &[String]) -> Vec<String> {
    rules
        .iter()
        .map(|rule| rule.trim())
        .filter(|rule| !rule.is_empty())
        .map(str::to_owned)
        .collect()
}

impl AccessPage {
    pub(super) fn new(original: AccessSettings) -> Self {
        Self {
            draft: original.clone(),
            original,
        }
    }

    /// The draft's rules as they'd be sent.
    fn rules(&self) -> Vec<String> {
        kept(&self.draft.rules)
    }

    pub fn change(&self) -> Option<ServerSettingsChange> {
        let (was, draft) = (&self.original, &self.draft);
        // Rules written while they're off change nothing, nor do the spaces
        // around those another client wrote.
        let rules = (draft.rules_on != was.rules_on
            || (draft.rules_on && self.rules() != kept(&was.rules)))
        .then(|| (draft.rules_on, self.rules()));
        let age_restricted =
            (draft.age_restricted != was.age_restricted).then_some(draft.age_restricted);
        (rules.is_some() || age_restricted.is_some()).then_some(ServerSettingsChange::Access {
            rules,
            age_restricted,
        })
    }

    pub fn problem(&self) -> Option<String> {
        (self.draft.rules_on && self.rules().is_empty())
            .then(|| "Write at least one rule, or turn Server Rules off.".to_owned())
    }

    pub(super) fn input(&mut self, input: ServerAccessInput) {
        let draft = &mut self.draft;
        match input {
            ServerAccessInput::Rules(on) => {
                draft.rules_on = on;
                if on && draft.rules.is_empty() {
                    draft.rules.push(String::new());
                }
            }
            ServerAccessInput::Rule(at, text) => {
                if let Some(rule) = draft.rules.get_mut(at) {
                    *rule = text.chars().take(RULE_LIMIT).collect();
                }
            }
            ServerAccessInput::Add(text) => {
                let text: String = text.chars().take(RULE_LIMIT).collect();
                // An example takes the place of a rule not written yet.
                let empty = draft
                    .rules
                    .iter()
                    .position(|rule| rule.trim().is_empty())
                    .filter(|_| !text.is_empty());
                match empty {
                    Some(at) => draft.rules[at] = text,
                    None if draft.rules.len() < RULES_MOST => draft.rules.push(text),
                    None => {}
                }
            }
            ServerAccessInput::Remove(at) => {
                if at < draft.rules.len() {
                    draft.rules.remove(at);
                }
            }
            ServerAccessInput::Move(from, to) => {
                if from < draft.rules.len() && to < draft.rules.len() {
                    let rule = draft.rules.remove(from);
                    draft.rules.insert(to, rule);
                }
            }
            ServerAccessInput::AgeRestricted(on) => draft.age_restricted = on,
        }
    }

    /// The server changed elsewhere: what the draft didn't change follows.
    pub(super) fn follow(&mut self, changed: &GuildSettings) {
        let (was, draft) = (&mut self.original, &mut self.draft);
        was.way = changed.join_way();
        draft.way = was.way;
        if draft.age_restricted == was.age_restricted {
            draft.age_restricted = changed.age_restricted;
        }
        was.age_restricted = changed.age_restricted;
        let on = changed.has(RULES_GATE) && !was.rules.is_empty();
        if draft.rules_on == was.rules_on {
            draft.rules_on = on;
        }
        was.rules_on = on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(on: bool, rules: &[&str]) -> AccessPage {
        AccessPage::new(AccessSettings {
            rules_on: on,
            rules: rules.iter().map(|&rule| rule.to_owned()).collect(),
            ..Default::default()
        })
    }

    #[test]
    fn rules_are_saved_whole_and_only_when_they_change() {
        let mut page = page(false, &[]);
        page.input(ServerAccessInput::Rules(true));
        assert_eq!(page.draft.rules, [""], "a field to write the first in");
        assert!(page.problem().is_some());
        page.input(ServerAccessInput::Rule(0, "  Be kind ".into()));
        page.input(ServerAccessInput::Add(String::new()));
        // The example goes where nothing is written yet.
        page.input(ServerAccessInput::Add("No spam".into()));
        page.input(ServerAccessInput::Add(String::new()));
        page.input(ServerAccessInput::Move(1, 0));
        assert!(page.problem().is_none());
        let Some(ServerSettingsChange::Access {
            rules: Some((true, rules)),
            age_restricted: None,
        }) = page.change()
        else {
            panic!("the rules change");
        };
        assert_eq!(rules, ["No spam", "Be kind"]);
        // Off again as it was: nothing to save, whatever was written.
        page.input(ServerAccessInput::Rules(false));
        assert!(page.change().is_none() && page.problem().is_none());
    }

    #[test]
    fn spaces_around_a_rule_discord_has_are_no_change() {
        let mut page = page(true, &["Be kind \n", "", " No spam"]);
        assert!(page.change().is_none());
        page.input(ServerAccessInput::Rule(0, "Be kinder".into()));
        assert!(page.change().is_some());
    }

    #[test]
    fn a_rule_and_the_list_stop_at_discords_limits() {
        let mut page = page(true, &["Be kind"]);
        page.input(ServerAccessInput::Rule(0, "x".repeat(400)));
        assert_eq!(page.draft.rules[0].chars().count(), RULE_LIMIT);
        page.input(ServerAccessInput::Rule(9, "nowhere".into()));
        for at in 0..20 {
            page.input(ServerAccessInput::Add(format!("rule {at}")));
        }
        assert_eq!(page.draft.rules.len(), RULES_MOST);
        page.input(ServerAccessInput::Remove(99));
        page.input(ServerAccessInput::Move(0, 99));
        assert_eq!(page.draft.rules.len(), RULES_MOST);
    }

    #[test]
    fn a_change_elsewhere_leaves_the_draft_alone() {
        let mut page = page(false, &["Be kind"]);
        page.input(ServerAccessInput::AgeRestricted(true));
        page.follow(&GuildSettings {
            features: vec![RULES_GATE.into(), "DISCOVERABLE".into()],
            ..Default::default()
        });
        assert!(page.draft.rules_on && page.draft.age_restricted);
        assert_eq!(page.draft.way, crate::chat::JoinWay::Discoverable);
        assert!(matches!(
            page.change(),
            Some(ServerSettingsChange::Access {
                rules: None,
                age_restricted: Some(true)
            })
        ));
    }
}
