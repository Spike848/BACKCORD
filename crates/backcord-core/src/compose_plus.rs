//! Composer plug-ins from Testcord's list, in Plugins › Writing and sending:
//! Custom Commands, More Commands, Auto Vaporwave, Signature, Word Guard,
//! Plus Reacts, Sed Edit, Message Burst and Better GIF Picker; the window
//! reads its own composer switches from its preferences. Each is off until
//! the window hands its settings here ([`set`]); all of them act only on
//! what this account writes and sends itself, never on their own.

/// The plug-ins' settings, as the window keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Custom Commands: `/name` and the text it becomes; none is off.
    pub commands: Vec<(String, String)>,
    /// Blanks in Saved Replies: their `{named}` blanks are to fill
    /// (`saved_replies.rs`).
    pub blanks: bool,
    /// More Commands: `/google`, `/spaceout`, `/starify` and the rest.
    pub more_commands: bool,
    /// Auto Vaporwave: every message in full-width letters.
    pub vaporwave: bool,
    /// Signature: the text added under every message; empty is off.
    pub signature: String,
    /// Word Guard: the words watched for, lower case; none is off.
    pub guard_words: Vec<String>,
    /// Word Guard blocks the message rather than hiding the words.
    pub guard_blocks: bool,
    /// Plus Reacts: `+:emoji:` reacts to the last message.
    pub plus_reacts: bool,
    /// Sed Edit: `s/old/new/` edits your last message.
    pub sed: bool,
    /// Message Burst: seconds within which a message joins your last; 0 is off.
    pub burst_secs: u64,
    /// Better GIF Picker: the GIF picker opens on the favourites.
    pub gif_favorites: bool,
}

#[cfg(not(test))]
static CONFIG: std::sync::RwLock<Option<Config>> = std::sync::RwLock::new(None);

#[cfg(any(test, feature = "test-fixtures"))]
thread_local! {
    /// A test's own settings, once it sets them: the tests, side by side,
    /// don't run each other's plug-ins. Its other threads read the
    /// program's, as a [`crate::shared::Shared`]'s; this crate's own
    /// tests, the defaults.
    static TEST_CONFIG: std::cell::RefCell<Option<Config>> = const { std::cell::RefCell::new(None) };
}

/// Sets what the plug-ins do.
pub fn set(config: Config) {
    #[cfg(any(test, feature = "test-fixtures"))]
    let _ = TEST_CONFIG.try_with(|kept| *kept.borrow_mut() = Some(config.clone()));
    #[cfg(not(test))]
    {
        *CONFIG
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(config);
    }
}

/// Reads the settings.
pub fn with<R>(read: impl FnOnce(&Config) -> R) -> R {
    #[cfg(any(test, feature = "test-fixtures"))]
    let read = {
        let own = TEST_CONFIG
            .try_with(|kept| kept.borrow().clone())
            .ok()
            .flatten();
        match own {
            Some(config) => return read(&config),
            None => read,
        }
    };
    #[cfg(test)]
    return read(&Config::default());
    #[cfg(not(test))]
    {
        let kept = CONFIG
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match kept.as_ref() {
            Some(config) => read(config),
            None => read(&Config::default()),
        }
    }
}

/// Custom Commands as written in Settings: each `name = text`, after a
/// `;` or on a line of its own
/// (or `name: text`), the name without its `/`; `{text}` in the text
/// takes what follows the command. Lines without a name are left out.
/// Settings' list marks what stands for itself with [`LITERAL`].
pub fn parse_commands(written: &str) -> Vec<(String, String)> {
    pieces(written)
        .into_iter()
        .filter_map(|line| {
            let at = line.find(['=', ':'])?;
            let name = line[..at].trim().trim_start_matches('/').to_lowercase();
            let text = line[at + 1..].trim();
            (!name.is_empty() && !name.contains(char::is_whitespace) && !text.is_empty())
                .then(|| (name, unmarked(text)))
        })
        .collect()
}

/// Before a letter of a saved text that stands for itself: a semicolon that
/// parts nothing, the `n` of a `\n` that isn't a new line. No key types
/// it, so what was written by hand before Settings had a list, a backslash
/// before a `;` too, reads as it always did.
pub(crate) const LITERAL: char = '\u{1b}';

/// A saved text as it's meant: `\n` a new line, and no [`LITERAL`].
pub(crate) fn unmarked(text: &str) -> String {
    text.replace("\\n", "\n").replace(LITERAL, "")
}

/// What `;` and line ends part, but those after a [`LITERAL`], which stays
/// for [`unmarked`].
pub(crate) fn pieces(written: &str) -> Vec<String> {
    let mut pieces = vec![String::new()];
    let mut letters = written.chars();
    while let Some(letter) = letters.next() {
        if matches!(letter, '\n' | ';') {
            pieces.push(String::new());
        } else if let Some(piece) = pieces.last_mut() {
            piece.push(letter);
            if letter == LITERAL {
                piece.extend(letters.next());
            }
        }
    }
    pieces
}

/// Word Guard's words as written: separated by commas or lines.
pub fn parse_words(written: &str) -> Vec<String> {
    written
        .split([',', '\n'])
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// The command `text` starts with: its name, lower case, and what follows.
pub(crate) fn split_command(text: &str) -> Option<(String, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let (name, after) = match rest.find(char::is_whitespace) {
        Some(at) => (&rest[..at], rest[at..].trim()),
        None => (rest, ""),
    };
    (!name.is_empty()).then(|| (name.to_lowercase(), after))
}

/// What a Custom Command or one of More Commands makes of `text`, when it
/// is one; `None` for any other text, which goes as it is.
pub fn command(text: &str) -> Option<String> {
    let (name, rest) = split_command(text)?;
    with(|config| {
        if let Some((_, made)) = config.commands.iter().find(|(own, _)| *own == name) {
            return Some(if made.contains("{text}") {
                made.replace("{text}", rest)
            } else if rest.is_empty() {
                made.clone()
            } else {
                format!("{made} {rest}")
            });
        }
        if config.more_commands {
            return more_command(&name, rest);
        }
        None
    })
}

/// One of More Commands, by its name, on what follows it.
fn more_command(name: &str, rest: &str) -> Option<String> {
    Some(match name {
        "google" if !rest.is_empty() => {
            format!("https://www.google.com/search?q={}", query(rest))
        }
        "ddg" if !rest.is_empty() => format!("https://duckduckgo.com/?q={}", query(rest)),
        "spaceout" if !rest.is_empty() => space_out(rest),
        "starify" if !rest.is_empty() => format!("✨ {rest} ✨"),
        "reverse" if !rest.is_empty() => rest.chars().rev().collect(),
        "mock" if !rest.is_empty() => mock(rest),
        "vaporwave" if !rest.is_empty() => full_width(rest),
        "lenny" => {
            if rest.is_empty() {
                "( ͡° ͜ʖ ͡°)".to_owned()
            } else {
                format!("{rest} ( ͡° ͜ʖ ͡°)")
            }
        }
        _ => return None,
    })
}

/// Words for a search address: letters and digits as they are, the rest
/// percent-encoded, spaces as `+`.
pub fn query(words: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in words.trim().bytes() {
        match byte {
            b' ' => out.push('+'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                write!(out, "%{byte:02X}").ok();
            }
        }
    }
    out
}

/// `t e x t`: a space between letters, three between words.
pub fn space_out(text: &str) -> String {
    let mut out = String::new();
    for (at, word) in text.split_whitespace().enumerate() {
        if at > 0 {
            out.push_str("   ");
        }
        let letters: Vec<String> = word.chars().map(String::from).collect();
        out.push_str(&letters.join(" "));
    }
    out
}

/// aLtErNaTiNg case, letters only counted.
pub fn mock(text: &str) -> String {
    let mut upper = false;
    text.chars()
        .map(|letter| {
            if letter.is_alphabetic() {
                upper = !upper;
                if upper {
                    letter.to_lowercase().collect::<String>()
                } else {
                    letter.to_uppercase().collect::<String>()
                }
            } else {
                letter.to_string()
            }
        })
        .collect()
}

/// Full-width letters, digits and signs, as vaporwave writes them; links,
/// mentions, custom emoji and code are left as they are.
pub fn full_width(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    // Lines apart too: a mention or link that starts one is a word.
    for piece in text.split_inclusive([' ', '\n']) {
        let (word, after) = if let Some(word) = piece.strip_suffix(' ') {
            (word, "\u{3000}")
        } else if let Some(word) = piece.strip_suffix('\n') {
            (word, "\n")
        } else {
            (piece, "")
        };
        let keep = word.contains("://")
            || word.starts_with('<')
            || word.starts_with(':')
            || word.contains('`')
            || word.starts_with('@');
        if keep {
            out.push_str(word);
        } else {
            out.extend(word.chars().map(|letter| match letter {
                '!'..='~' => char::from_u32(letter as u32 - 0x21 + 0xFF01).unwrap_or(letter),
                other => other,
            }));
        }
        out.push_str(after);
    }
    out
}

/// What Word Guard makes of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Guard {
    /// Nothing watched for is in it.
    Pass,
    /// The words watched for, starred out.
    Censored(String),
    /// It isn't sent: the first word found.
    Blocked(String),
}

/// Word Guard on `text`, with the words and the way the settings say.
pub fn guard(text: &str) -> Guard {
    with(|config| guard_with(text, &config.guard_words, config.guard_blocks))
}

fn guard_with(text: &str, words: &[String], blocks: bool) -> Guard {
    let lower = text.to_lowercase();
    let Some(found) = words.iter().find(|word| lower.contains(word.as_str())) else {
        return Guard::Pass;
    };
    if blocks {
        return Guard::Blocked(found.clone());
    }
    let mut out = text.to_owned();
    for word in words {
        let pattern = regex::RegexBuilder::new(&regex::escape(word))
            .case_insensitive(true)
            .build();
        if let Ok(pattern) = pattern {
            let stars = "\\*".repeat(word.chars().count());
            out = pattern.replace_all(&out, stars.as_str()).into_owned();
        }
    }
    Guard::Censored(out)
}

/// Auto Vaporwave and Signature on a message about to go: its text in
/// full-width letters, then the signature under it, as the settings say.
pub fn dress(text: &str) -> String {
    with(|config| {
        let mut out = if config.vaporwave {
            full_width(text)
        } else {
            text.to_owned()
        };
        let signature = config.signature.trim();
        if !signature.is_empty() && !out.trim().is_empty() {
            out.push('\n');
            out.push_str(&signature.replace("\\n", "\n"));
        }
        out
    })
}

/// Plus Reacts: `+:name:` (or `+` and an emoji) reacts to the last
/// message, each `+` more to one higher up. How far up (1 for the last),
/// and the emoji's name or the emoji itself.
pub fn plus_react(text: &str) -> Option<(usize, String)> {
    let text = text.trim();
    let pluses = text.chars().take_while(|letter| *letter == '+').count();
    if pluses == 0 {
        return None;
    }
    let emoji = text[pluses..].trim();
    if emoji.is_empty() || emoji.contains(char::is_whitespace) {
        return None;
    }
    if let Some(name) = emoji
        .strip_prefix(':')
        .and_then(|rest| rest.strip_suffix(':'))
    {
        return (!name.is_empty() && !name.contains(':')).then(|| (pluses, name.to_owned()));
    }
    // An emoji itself: no letters or digits in it, as a word would have,
    // and more than punctuation, as `+?` is a message.
    (!emoji.is_ascii() && !emoji.chars().any(char::is_alphanumeric))
        .then(|| (pluses, emoji.to_owned()))
}

/// Sed Edit: `s/old/new/` with `g` for every match and `i` for any case;
/// `old` a regular expression whose groups `new` may use (`$1`).
#[derive(Clone, Debug)]
pub struct Sed {
    pattern: regex::Regex,
    replace: String,
    global: bool,
}

impl Sed {
    /// The sed edit `text` asks for, if it's one.
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.trim().strip_prefix("s/")?;
        let mut parts = Vec::new();
        let mut part = String::new();
        let mut letters = rest.chars();
        while let Some(letter) = letters.next() {
            match letter {
                '\\' => match letters.next() {
                    Some('/') => part.push('/'),
                    Some(other) => {
                        part.push('\\');
                        part.push(other);
                    }
                    None => part.push('\\'),
                },
                '/' => parts.push(std::mem::take(&mut part)),
                other => part.push(other),
            }
        }
        // The last `/` may be left out: what's left is the replacement.
        let flags = if parts.len() == 2 {
            part
        } else if parts.len() == 1 {
            parts.push(std::mem::take(&mut part));
            String::new()
        } else {
            return None;
        };
        if parts[0].is_empty() || !flags.chars().all(|flag| matches!(flag, 'g' | 'i')) {
            return None;
        }
        let pattern = regex::RegexBuilder::new(&parts[0])
            .case_insensitive(flags.contains('i'))
            .size_limit(1 << 20)
            .build()
            .ok()?;
        Some(Self {
            pattern,
            replace: parts[1].clone(),
            global: flags.contains('g'),
        })
    }

    /// `text` with the edit made; `None` when nothing matched.
    pub fn apply(&self, text: &str) -> Option<String> {
        if !self.pattern.is_match(text) {
            return None;
        }
        Some(if self.global {
            self.pattern
                .replace_all(text, self.replace.as_str())
                .into_owned()
        } else {
            self.pattern
                .replace(text, self.replace.as_str())
                .into_owned()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_commands_expand_and_more_commands_need_their_switch() {
        set(Config {
            commands: parse_commands(
                "hi = Hello there!\n/sig: -- {text} --\nbroken line\n= nothing",
            ),
            ..Config::default()
        });
        assert_eq!(command("/hi").as_deref(), Some("Hello there!"));
        assert_eq!(
            command("/HI friend").as_deref(),
            Some("Hello there! friend")
        );
        assert_eq!(command("/sig me").as_deref(), Some("-- me --"));
        assert_eq!(command("/google cats"), None, "More Commands is off");
        assert_eq!(command("hi"), None);
        set(Config {
            more_commands: true,
            ..Config::default()
        });
        assert_eq!(
            command("/google rust & iced").as_deref(),
            Some("https://www.google.com/search?q=rust+%26+iced")
        );
        assert_eq!(command("/spaceout hi you").as_deref(), Some("h i   y o u"));
        assert_eq!(command("/starify wow").as_deref(), Some("✨ wow ✨"));
        assert_eq!(command("/reverse abc").as_deref(), Some("cba"));
        assert_eq!(command("/mock hello").as_deref(), Some("hElLo"));
        assert_eq!(command("/vaporwave ab1").as_deref(), Some("ａｂ１"));
        assert_eq!(command("/google"), None, "nothing to search");
        set(Config::default());
    }

    #[test]
    fn dress_writes_full_width_and_signs() {
        set(Config {
            vaporwave: true,
            signature: "- me".into(),
            ..Config::default()
        });
        assert_eq!(dress("hi there"), "ｈｉ\u{3000}ｔｈｅｒｅ\n- me");
        assert_eq!(
            dress("see https://a.b <@1>"),
            "ｓｅｅ\u{3000}https://a.b\u{3000}<@1>\n- me"
        );
        assert_eq!(dress("hi\n<@1> a"), "ｈｉ\n<@1>\u{3000}ａ\n- me");
        set(Config::default());
        assert_eq!(dress("plain"), "plain");
    }

    #[test]
    fn word_guard_stars_or_blocks() {
        let words = parse_words("bad, Worse\n");
        assert_eq!(words, ["bad", "worse"]);
        assert_eq!(guard_with("all good", &words, false), Guard::Pass);
        assert_eq!(
            guard_with("BAD and worse", &words, false),
            Guard::Censored("\\*\\*\\* and \\*\\*\\*\\*\\*".into())
        );
        assert_eq!(
            guard_with("so bad", &words, true),
            Guard::Blocked("bad".into())
        );
    }

    #[test]
    fn plus_reacts_read_how_far_up_and_the_emoji() {
        assert_eq!(plus_react("+:fire:"), Some((1, "fire".into())));
        assert_eq!(plus_react("+++:thumbsup:"), Some((3, "thumbsup".into())));
        assert_eq!(plus_react("+👍"), Some((1, "👍".into())));
        assert_eq!(plus_react("+1"), None);
        assert_eq!(plus_react("+ok then"), None);
        assert_eq!(plus_react("+?"), None);
        assert_eq!(plus_react("+:)"), None);
        assert_eq!(plus_react("hello"), None);
    }

    #[test]
    fn sed_edits_once_or_everywhere() {
        let sed = Sed::parse("s/cat/dog/").unwrap();
        assert_eq!(sed.apply("cat cat").as_deref(), Some("dog cat"));
        let sed = Sed::parse("s/CAT/dog/gi").unwrap();
        assert_eq!(sed.apply("cat Cat").as_deref(), Some("dog dog"));
        let sed = Sed::parse("s/(\\w+) (\\w+)/$2 $1").unwrap();
        assert_eq!(sed.apply("hello world").as_deref(), Some("world hello"));
        let sed = Sed::parse("s/a\\/b/c/").unwrap();
        assert_eq!(sed.apply("a/b").as_deref(), Some("c"));
        assert!(Sed::parse("s/x/y/q").is_none());
        assert!(Sed::parse("s//y/").is_none());
        assert!(Sed::parse("so/what").is_none());
        assert!(Sed::parse("s/x/y/").unwrap().apply("zzz").is_none());
    }
}
