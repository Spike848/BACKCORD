//! Mass Mention Shield (`settings/pages/guard_extras_page.rs`): a message that
//! mentions many people or roles, or @everyone and @here, shows covered,
//! as Content Warning's, until it's clicked.

use backcord_core::{
    chat::ChatMessage,
    mention::{Mentioned, Target},
};

use crate::settings::guard_extras_page::mention_shield;

/// Whether `mentions` are a mass mention: `count` people and roles or
/// more, each counted once, or everyone when `everyone` counts.
pub fn mass(mentions: &[Mentioned], count: usize, everyone: bool) -> bool {
    let mut people = 0;
    for mention in mentions {
        match mention.target {
            Target::Everyone if everyone => return true,
            Target::User(_) | Target::Role(_) => people += 1,
            _ => {}
        }
    }
    people >= count
}

/// Whether the shield covers `message`: someone else's, while it's on.
pub fn covers(prefs: &crate::layout::Prefs, message: &ChatMessage) -> bool {
    if message.own || message.notice.is_some() || message.mentions.is_empty() {
        return false;
    }
    mention_shield(prefs).is_some_and(|(count, everyone)| mass(&message.mentions, count, everyone))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mention(target: Target) -> Mentioned {
        Mentioned {
            text: "@x".into(),
            target,
            color: None,
            at: vec![0, 9],
        }
    }

    #[test]
    fn many_people_or_everyone_make_a_mass_mention() {
        let people: Vec<Mentioned> = (0..4)
            .map(|id| mention(Target::User(id.to_string())))
            .chain([mention(Target::Channel("c".into()))])
            .collect();
        assert!(!mass(&people, 5, true), "four people and a channel");
        assert!(mass(&people, 4, true));
        let everyone = [mention(Target::Everyone)];
        assert!(mass(&everyone, 5, true));
        assert!(!mass(&everyone, 5, false), "spared when chosen");
        let mut role = people;
        role.push(mention(Target::Role("r".into())));
        assert!(mass(&role, 5, false), "a role counts as one");
    }
}
