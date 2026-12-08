//! Fun Commands, in Plugins: playful rewrites typed in the composer and
//! done here before the message goes, as Discord's dice roll is: `/clap`,
//! `/ington`, `/native`, `/uwu` (or `/nya`), `/kitten`, `/reverse`, `/ship` and
//! `/vibe`; and Sent From My Uname's signature. Nothing here talks to
//! Discord: the composer sends what these give back, as the user sends it.

use std::hash::{BuildHasher, Hash, Hasher, RandomState};

/// A fresh seed for the rewrites that pick at random.
pub fn seed() -> u64 {
    RandomState::new().hash_one(std::time::SystemTime::now())
}

/// The commands, as typed after `/`, with what each does, in English
/// for the window to translate.
pub const COMMANDS: [(&str, &str); 9] = [
    ("clap", "Puts 👏 between the words"),
    ("ington", "Adds 'ington' to a word at random"),
    ("native", "No capitals and no punctuation"),
    ("uwu", "Turns it into uwu speak"),
    ("nya", "Turns it into uwu speak"),
    ("kitten", "Turns it into silly kitten speak"),
    ("reverse", "Writes it backwards"),
    ("ship", "How well two people match"),
    ("vibe", "Sends a random vaporwave mood"),
];

/// What a composer's text becomes with Fun Commands, when it starts with
/// one of [`COMMANDS`] and a space (or, for `/vibe`, nothing); `None` for
/// any other text, or a command without the text it needs.
pub fn asked(text: &str, seed: u64) -> Option<String> {
    let rest = text.trim_start().strip_prefix('/')?;
    let (name, after) = match rest.find(char::is_whitespace) {
        Some(at) => (&rest[..at], rest[at..].trim()),
        None => (rest, ""),
    };
    let name = name.to_ascii_lowercase();
    if name == "vibe" {
        return Some(vibe(seed));
    }
    if after.is_empty() || !COMMANDS.iter().any(|(known, _)| *known == name) {
        return None;
    }
    Some(match name.as_str() {
        "clap" => clap(after),
        "ington" => ington(after, seed),
        "native" => native(after),
        "uwu" | "nya" => nya(after, seed),
        "kitten" => kitten(after, seed),
        "reverse" => reverse(after),
        "ship" => ship(after)?,
        _ => return None,
    })
}

/// 👏 between every word.
pub fn clap(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" 👏 ")
}

/// "ington" after one word picked at random, of those with letters.
pub fn ington(text: &str, seed: u64) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let picks: Vec<usize> = words
        .iter()
        .enumerate()
        .filter(|(_, word)| word.chars().any(char::is_alphabetic))
        .map(|(at, _)| at)
        .collect();
    if picks.is_empty() {
        return text.to_owned();
    }
    let chosen = picks[(seed % picks.len() as u64) as usize];
    words
        .iter()
        .enumerate()
        .map(|(at, word)| {
            if at != chosen {
                return (*word).to_owned();
            }
            // Before any punctuation that ends it.
            let end = word
                .char_indices()
                .rev()
                .find(|(_, c)| c.is_alphanumeric())
                .map_or(word.len(), |(at, c)| at + c.len_utf8());
            format!("{}ington{}", &word[..end], &word[end..])
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// No capitals and no punctuation, as people chatting in their own
/// language write: apostrophes stay, as do links' and mentions' insides.
pub fn native(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            if word.contains("://") || word.starts_with('<') || word.starts_with(':') {
                return word.to_owned();
            }
            word.chars()
                .filter(|c| !matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '¡' | '¿'))
                .flat_map(char::to_lowercase)
                .collect()
        })
        .filter(|word: &String| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A small random number from `seed` and `salt`.
fn pick(seed: u64, salt: u64, of: usize) -> usize {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (seed, salt).hash(&mut hasher);
    (hasher.finish() % of as u64) as usize
}

/// uwu speak: r and l as w, "na" as "nya", and a face at the end.
pub fn nya(text: &str, seed: u64) -> String {
    const FACES: [&str; 6] = ["uwu", "owo", "nya~", ">w<", "^w^", ":3"];
    let mut out = String::with_capacity(text.len() + 8);
    let chars: Vec<char> = text.chars().collect();
    for (at, c) in chars.iter().enumerate() {
        match c {
            'r' | 'l' => out.push('w'),
            'R' | 'L' => out.push('W'),
            'n' | 'N' if matches!(chars.get(at + 1), Some('a' | 'A' | 'o' | 'O')) => {
                out.push(*c);
                out.push(if c.is_uppercase() { 'Y' } else { 'y' });
            }
            _ => out.push(*c),
        }
    }
    format!("{out} {}", FACES[pick(seed, 1, FACES.len())])
}

/// Silly kitten speak: soft and lower case, with a meow and a :3.
pub fn kitten(text: &str, seed: u64) -> String {
    const SOUNDS: [&str; 5] = ["meow", "mrrp", "nya", "purr", "mew"];
    let lower = text.to_lowercase();
    let words: Vec<String> = lower
        .split_whitespace()
        .map(|word| {
            word.replace("you", "u")
                .replace("per", "purr")
                .replace("pre", "purre")
                .replace("now", "meow")
        })
        .collect();
    let sound = SOUNDS[pick(seed, 2, SOUNDS.len())];
    format!("{sound}~ {} :3", words.join(" "))
}

/// Written backwards.
pub fn reverse(text: &str) -> String {
    text.chars().rev().collect()
}

/// How well the two people of `text` match, the same each time for the
/// same two: two words, or two parts around " and ", "&", "x" or "+".
pub fn ship(text: &str) -> Option<String> {
    let parts: Vec<&str> = [" and ", " & ", " x ", " + ", " e "]
        .iter()
        .find_map(|joint| text.split_once(joint))
        .map(|(one, two)| vec![one.trim(), two.trim()])
        .unwrap_or_else(|| text.split_whitespace().collect());
    let [one, two] = parts.as_slice() else {
        return None;
    };
    if one.is_empty() || two.is_empty() {
        return None;
    }
    let percent = ship_percent(one, two);
    let filled = (percent as usize + 5) / 10;
    let bar = format!("{}{}", "█".repeat(filled), "░".repeat(10 - filled));
    let verdict = match percent {
        0..=20 => "Not meant to be. 💔",
        21..=45 => "Just friends. 🤝",
        46..=70 => "There's something there. 💞",
        71..=90 => "A great match! 💖",
        _ => "Soulmates! 💘",
    };
    Some(format!(
        "💘 **{one}** + **{two}** = **{percent}%**\n`{bar}` {verdict}"
    ))
}

/// The two's match, 0 to 100, whichever is named first.
pub fn ship_percent(one: &str, two: &str) -> u8 {
    let mut names = [one.trim().to_lowercase(), two.trim().to_lowercase()];
    names.sort();
    // FNV-1a, so it's the same on every PC and every run.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in names.join("\u{1}").bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash % 101) as u8
}

/// A random vaporwave mood, in full-width letters.
pub fn vibe(seed: u64) -> String {
    const MOODS: [&str; 12] = [
        "aesthetic",
        "chill",
        "nostalgic",
        "dreamy",
        "sunset drive",
        "neon nights",
        "lo-fi",
        "cosmic",
        "mall soft",
        "retro",
        "midnight",
        "pastel",
    ];
    const SCENES: [&str; 8] = ["🌴", "🌅", "🗿", "🌊", "💾", "📼", "🌸", "🌌"];
    let mood = MOODS[pick(seed, 3, MOODS.len())];
    let scene = SCENES[pick(seed, 4, SCENES.len())];
    format!("{scene} ｖｉｂｅ ｃｈｅｃｋ: {} {scene}", full_width(mood))
}

/// Letters, digits and spaces in their full-width forms.
pub fn full_width(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            ' ' => '\u{3000}',
            '!'..='~' => char::from_u32(c as u32 - 0x21 + 0xFF01).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Sent From My Uname: the signature under each message, in Discord's
/// small text: this account's name and the system it writes from.
pub fn signature(user: &str) -> String {
    let system = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        "linux" => "Linux",
        other => other,
    };
    if user.trim().is_empty() {
        format!("-# Sent from my {system}")
    } else {
        format!("-# Sent from {user}'s {system}")
    }
}

/// `text` with the signature below, unless it's empty or signed already.
pub fn signed(text: &str, user: &str) -> String {
    let signature = signature(user);
    if text.trim().is_empty() || text.trim_end().ends_with(&signature) {
        return text.to_owned();
    }
    format!("{}\n{signature}", text.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_command_rewrites() {
        assert_eq!(
            asked("/clap this is fine", 0).unwrap(),
            "this 👏 is 👏 fine"
        );
        assert_eq!(asked("/reverse abc", 0).unwrap(), "cba");
        assert_eq!(
            asked("/native Hello, World! It's OK.", 0).unwrap(),
            "hello world it's ok"
        );
        assert_eq!(asked("/ington hi", 0).unwrap(), "hiington");
        assert!(asked("/uwu really", 0).unwrap().starts_with("weawwy "));
        assert!(asked("/nya no", 0).unwrap().starts_with("nyo "));
        let kitten = asked("/kitten See you NOW", 0).unwrap();
        assert!(kitten.ends_with(" :3"), "{kitten}");
        assert!(kitten.contains("see u meow"), "{kitten}");
        assert!(asked("/vibe", 7).unwrap().contains("ｖｉｂｅ"));
        assert_eq!(asked("/clap", 0), None);
        assert_eq!(asked("/claps a", 0), None);
        assert_eq!(asked("clap a", 0), None);
        assert_eq!(asked("/roll-dice 2", 0), None);
    }

    #[test]
    fn ington_keeps_punctuation_and_picks_words() {
        for seed in 0..20 {
            let out = ington("go home, now!", seed);
            assert!(out.matches("ington").count() == 1, "{out}");
            assert!(out.ends_with('!'), "{out}");
        }
        assert_eq!(ington("!!", 3), "!!");
    }

    #[test]
    fn ship_is_the_same_either_way() {
        assert_eq!(ship_percent("Ann", "Bob"), ship_percent("bob", "ann"));
        assert!(ship_percent("Ann", "Bob") <= 100);
        let said = asked("/ship Ann & Bob Ross", 0).unwrap();
        assert!(said.contains("**Ann** + **Bob Ross**"), "{said}");
        assert_eq!(asked("/ship alone", 0), None);
        assert!(asked("/ship ann bob", 0).is_some());
    }

    #[test]
    fn signature_goes_once() {
        let once = signed("hi", "ally");
        assert!(once.starts_with("hi\n-# Sent from ally's "), "{once}");
        assert_eq!(signed(&once, "ally"), once);
        assert_eq!(signed("  ", "ally"), "  ");
    }

    #[test]
    fn full_width_letters() {
        assert_eq!(full_width("ab 1"), "ａｂ\u{3000}１");
    }
}
