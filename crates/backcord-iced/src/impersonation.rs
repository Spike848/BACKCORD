//! Impersonation Alert (`settings/pages/guard_extras_page.rs`): someone who
//! isn't a friend of this account but writes under a name almost the same
//! as a friend's gets a mark by their name in chat, as scammers who pose as
//! a friend do. Names are compared by what they look like: case, spaces,
//! punctuation, accents and look-alike letters and digits aside.

use std::{cell::RefCell, collections::HashMap};

use backcord_core::application::{AppState, Relation};
use iced::{Element, widget::tooltip};

use crate::{app::Message, controls, pictures::Icon};

/// The shortest name, as compared, that's looked at: shorter ones match by
/// chance.
const SHORTEST: usize = 3;
/// From this length on, one letter changed, added or missing still counts.
const NEAR_FROM: usize = 5;

/// What `name` looks like: lower case, without spaces, punctuation or
/// invisible characters, each look-alike as the letter it passes for.
pub fn skeleton(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            '0' | 'о' | 'ο' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            '1' | 'i' | '|' | '!' | 'і' | 'ı' | 'ì' | 'í' | 'î' | 'ï' | 'ł' => 'l',
            '3' | 'е' | 'ё' | 'è' | 'é' | 'ê' | 'ë' | 'ε' => 'e',
            '4' | '@' | 'а' | 'α' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            '5' | '$' | 'ѕ' => 's',
            '7' | 'т' => 't',
            '8' | 'в' | 'β' => 'b',
            'с' | 'ç' => 'c',
            'р' | 'ρ' => 'p',
            'х' | 'χ' => 'x',
            'у' | 'ý' | 'ÿ' => 'y',
            'к' | 'κ' => 'k',
            'м' => 'm',
            'н' => 'h',
            'ù' | 'ú' | 'û' | 'ü' | 'υ' => 'u',
            'ñ' | 'η' => 'n',
            c if c.is_alphanumeric() => c,
            _ => continue,
        };
        out.push(plain);
    }
    out.replace("rn", "m").replace("vv", "w")
}

/// Whether two names, as [`skeleton`] gives them, pass for each other:
/// the same, or from [`NEAR_FROM`] letters on, one letter apart.
pub fn alike(a: &str, b: &str) -> bool {
    if a.chars().count() < SHORTEST || b.chars().count() < SHORTEST {
        return false;
    }
    if a == b {
        return true;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if short.len() < NEAR_FROM || long.len() - short.len() > 1 {
        return false;
    }
    let same_start = short
        .iter()
        .zip(long.iter())
        .take_while(|(a, b)| a == b)
        .count();
    if short.len() == long.len() {
        // One letter changed.
        short[same_start + 1..] == long[same_start + 1..]
    } else {
        // One letter added.
        short[same_start..] == long[same_start + 1..]
    }
}

/// The friends' names as [`skeleton`] gives them, and the answers
/// [`of`] gave, for the friends as the people lists last were: every row
/// asks on every layout, and a friend's skeleton is made once.
#[derive(Default)]
struct Memo {
    /// `AppState::people_changes`, and where the friends were and how many.
    made_for: Option<(u64, usize, usize)>,
    /// Each friend's id, name and skeleton.
    friends: Vec<(String, String, String)>,
    /// By user, then by the name they write under.
    answers: HashMap<String, HashMap<String, Option<String>>>,
    /// How many answers [`Memo::answers`] holds.
    kept: usize,
}

/// Answers kept before they're all let go, so a busy channel's many
/// authors don't keep growing it.
const MOST_ANSWERS: usize = 2048;

thread_local! {
    static MEMO: RefCell<Memo> = RefCell::default();
}

/// The friend whose name `author`, the name `user` writes under, passes
/// for; none for this account, its friends and bots.
pub fn of(state: &AppState, user: &str, author: &str) -> Option<String> {
    if matches!(
        state.relation(user),
        Relation::Me | Relation::Friend | Relation::Bot
    ) {
        return None;
    }
    MEMO.with_borrow_mut(|memo| {
        let key = (
            state.people_changes,
            state.friends.as_ptr() as usize,
            state.friends.len(),
        );
        if memo.made_for != Some(key) {
            memo.friends = state
                .friends
                .iter()
                .map(|friend| {
                    (
                        friend.id.clone(),
                        friend.name.clone(),
                        skeleton(&friend.name),
                    )
                })
                .collect();
            memo.answers.clear();
            memo.kept = 0;
            memo.made_for = Some(key);
        }
        if let Some(answer) = memo.answers.get(user).and_then(|known| known.get(author)) {
            return answer.clone();
        }
        let written = skeleton(author);
        let answer = (written.chars().count() >= SHORTEST)
            .then(|| {
                memo.friends
                    .iter()
                    .filter(|(id, _, _)| id != user)
                    .find(|(_, _, shape)| alike(&written, shape))
                    .map(|(_, name, _)| name.clone())
            })
            .flatten();
        if memo.kept >= MOST_ANSWERS {
            memo.answers.clear();
            memo.kept = 0;
        }
        memo.kept += 1;
        memo.answers
            .entry(user.to_owned())
            .or_default()
            .insert(author.to_owned(), answer.clone());
        answer
    })
}

/// The mark by the name: a warning triangle, which says under the pointer
/// whose name it resembles.
pub fn mark<'a>(look: crate::look::Look<'a>, friend: &str, size: f32) -> Element<'a, Message> {
    let theme = look.theme;
    let tip = backcord_iced_kit::i18n::tr("Not your friend {name}: only the name is alike")
        .replace("{name}", friend);
    tooltip(
        look.glyph(Icon::TriangleAlert, size as u32, theme.danger),
        controls::tip(theme, tip),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_alike_names_pass_for_each_other() {
        let like = |a: &str, b: &str| alike(&skeleton(a), &skeleton(b));
        assert!(like("Marco Rossi", "marco_rossi"), "case and punctuation");
        assert!(like("Marco Rossi", "Marc0 R0ssi"), "digits for letters");
        assert!(like("Kevin", "Kevln"), "l for i");
        assert!(like("Morning", "Moming"), "rn for m");
        assert!(like("Вob the Builder", "Bob the Builder"), "Cyrillic");
        assert!(like("Alessandro", "Alesandro"), "a letter missing");
        assert!(like("Federica", "Federika"), "a letter changed");
        assert!(!like("Anna", "Anne"), "too short for a near match");
        assert!(!like("Al", "al"), "too short at all");
        assert!(!like("Marco Rossi", "Marta Rossi"));
        assert!(!like("Federica", "Federico Bianchi"));
    }

    /// The answers kept follow the friends: a renamed friend is passed for
    /// under the new name once the people lists say they changed.
    #[test]
    fn kept_answers_follow_the_friends() {
        let friend = |name: &str| backcord_core::chat::Friend {
            id: "pal".into(),
            name: name.into(),
            nickname: None,
            avatar: None,
            decoration: None,
            presence: None,
            activity: None,
            activities: Default::default(),
            since: None,
        };
        let mut state = AppState::default();
        state.friends.push(friend("Marco Rossi"));
        state.people_changed();
        for _ in 0..2 {
            assert_eq!(
                of(&state, "who", "Marc0 R0ssi").as_deref(),
                Some("Marco Rossi")
            );
        }
        assert_eq!(of(&state, "who", "Someone Else"), None);
        assert_eq!(
            of(&state, "pal", "Marco Rossi"),
            None,
            "the friend themself"
        );
        state.friends[0] = friend("Federica");
        state.people_changed();
        assert_eq!(of(&state, "who", "Marc0 R0ssi"), None);
        assert_eq!(of(&state, "who", "Federika").as_deref(), Some("Federica"));
    }
}
