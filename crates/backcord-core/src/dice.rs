//! Discord's dice roll from the composer: `/roll-dice`, with how many dice
//! and how many sides, as Discord's new client offers it among its built-in
//! commands, sends an ordinary message saying what came up ("I rolled 2 D6
//! and got **9**!"). See "Writing" in docs/client/writing.md.

use std::hash::{BuildHasher, RandomState};

/// The command, as Discord names it.
pub const COMMAND: &str = "/roll-dice";
/// The most dice one roll takes, and the most sides a die has.
pub const MOST_DICE: u32 = 100;
pub const MOST_SIDES: u32 = 1000;

/// A roll: how many dice of how many sides, and what they came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roll {
    pub count: u32,
    pub sides: u32,
    pub total: u64,
}

/// The dice a composer's text asks for: `/roll-dice`, then how many dice
/// (1 unless given) and how many sides (6 unless given), as two numbers or
/// as `2d6`; `None` for any other text, or numbers past the limits.
pub fn asked(text: &str) -> Option<(u32, u32)> {
    let rest = text.trim();
    let head = rest.get(..COMMAND.len())?;
    if !head.eq_ignore_ascii_case(COMMAND) {
        return None;
    }
    let rest = &rest[COMMAND.len()..];
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return None;
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    let (count, sides) = match words.as_slice() {
        [] => (1, 6),
        [one] => match one.split_once(['d', 'D']) {
            Some((count, sides)) => (
                if count.is_empty() {
                    1
                } else {
                    count.parse().ok()?
                },
                sides.parse().ok()?,
            ),
            None => (one.parse().ok()?, 6),
        },
        [count, sides] => (
            count.parse().ok()?,
            sides.trim_start_matches(['d', 'D']).parse().ok()?,
        ),
        _ => return None,
    };
    ((1..=MOST_DICE).contains(&count) && (2..=MOST_SIDES).contains(&sides))
        .then_some((count, sides))
}

/// Rolls `count` dice of `sides` sides.
pub fn roll(count: u32, sides: u32) -> Roll {
    let hasher = RandomState::new();
    let sides = sides.max(1);
    let total = (0..count)
        .map(|die| hasher.hash_one(die) % u64::from(sides) + 1)
        .sum();
    Roll {
        count,
        sides,
        total,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_reads_its_dice() {
        assert_eq!(asked("/roll-dice"), Some((1, 6)));
        assert_eq!(asked("/roll-dice 2"), Some((2, 6)));
        assert_eq!(asked("/roll-dice 2 20"), Some((2, 20)));
        assert_eq!(asked("/Roll-Dice 3d8 "), Some((3, 8)));
        assert_eq!(asked("/roll-dice d12"), Some((1, 12)));
        assert_eq!(asked("/roll-dicey"), None);
        assert_eq!(asked("/roll-dice 0"), None);
        assert_eq!(asked("/roll-dice 2 1"), None);
        assert_eq!(asked("roll-dice 2"), None);
    }

    #[test]
    fn a_roll_stays_within_its_dice() {
        for _ in 0..50 {
            let roll = roll(3, 6);
            assert!((3..=18).contains(&roll.total), "{roll:?}");
        }
    }
}
