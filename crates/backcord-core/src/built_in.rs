//! Discord's built-in commands, as its client offers them in the `/`
//! picker's "Built-In" section: `/shrug`, `/tableflip` and `/unflip` add
//! their faces to the message, `/me` sends it in italics, `/spoiler` hides
//! it, `/tts` sends it read aloud and `/nick` changes this account's
//! nickname in the server. See "Built-in commands" in
//! docs/client/writing.md.

/// A built-in command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltIn {
    Shrug,
    TableFlip,
    Unflip,
    Tts,
    Me,
    Spoiler,
    Nick,
}

/// Every built-in command, in the order Discord's client lists them.
pub const ALL: [BuiltIn; 7] = [
    BuiltIn::Shrug,
    BuiltIn::TableFlip,
    BuiltIn::Unflip,
    BuiltIn::Tts,
    BuiltIn::Me,
    BuiltIn::Spoiler,
    BuiltIn::Nick,
];

/// The faces the three add after the message, as Discord's client writes
/// them: the shrug's backslash doubled, so Markdown shows it.
const SHRUG: &str = r"¯\\_(ツ)_/¯";
const TABLE_FLIP: &str = "(╯°□°)╯︵ ┻━┻";
const UNFLIP: &str = "┬─┬ノ( º _ ºノ)";

impl BuiltIn {
    /// Its name, after the `/`.
    pub fn name(self) -> &'static str {
        match self {
            BuiltIn::Shrug => "shrug",
            BuiltIn::TableFlip => "tableflip",
            BuiltIn::Unflip => "unflip",
            BuiltIn::Tts => "tts",
            BuiltIn::Me => "me",
            BuiltIn::Spoiler => "spoiler",
            BuiltIn::Nick => "nick",
        }
    }

    /// What the picker says of it, in Discord's English.
    pub fn description(self) -> &'static str {
        match self {
            BuiltIn::Shrug => r"Appends ¯\_(ツ)_/¯ to your message.",
            BuiltIn::TableFlip => "Appends (╯°□°)╯︵ ┻━┻ to your message.",
            BuiltIn::Unflip => "Appends ┬─┬ノ( º _ ºノ) to your message.",
            BuiltIn::Tts => {
                "Use text-to-speech to read the message to all members currently viewing the channel."
            }
            BuiltIn::Me => "Displays text with emphasis.",
            BuiltIn::Spoiler => "Marks your message as a spoiler.",
            BuiltIn::Nick => "Change nickname on this server.",
        }
    }

    /// Whether it sends nothing without a message, as Discord's client
    /// requires its option.
    pub fn needs_text(self) -> bool {
        matches!(self, BuiltIn::Tts | BuiltIn::Me | BuiltIn::Spoiler)
    }

    /// The message it sends for `text`, what follows its name; none for
    /// `/nick`, which sends none.
    pub fn message(self, text: &str) -> Option<String> {
        let after = |face: &str| {
            if text.is_empty() {
                face.to_owned()
            } else {
                format!("{text} {face}")
            }
        };
        Some(match self {
            BuiltIn::Shrug => after(SHRUG),
            BuiltIn::TableFlip => after(TABLE_FLIP),
            BuiltIn::Unflip => after(UNFLIP),
            BuiltIn::Tts => text.to_owned(),
            BuiltIn::Me => format!("_{text}_"),
            BuiltIn::Spoiler => format!("||{text}||"),
            BuiltIn::Nick => return None,
        })
    }
}

/// The built-in command a composer's text starts with, `/` and its name,
/// then a space or nothing, and what follows, trimmed.
pub fn asked(text: &str) -> Option<(BuiltIn, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    ALL.into_iter().find_map(|command| {
        let name = command.name();
        let head = rest.get(..name.len())?;
        let after = &rest[name.len()..];
        (head.eq_ignore_ascii_case(name)
            && (after.is_empty() || after.starts_with(char::is_whitespace)))
        .then(|| (command, after.trim()))
    })
}

/// Whether `text` starts with `/`, `command`'s name, and a space, or ends
/// there.
pub fn starts(text: &str, command: BuiltIn) -> bool {
    asked(text).is_some_and(|(asked, _)| asked == command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reads_its_name_and_message() {
        assert_eq!(asked("/shrug"), Some((BuiltIn::Shrug, "")));
        assert_eq!(asked("/Me  waves "), Some((BuiltIn::Me, "waves")));
        assert_eq!(asked("/nick Ally"), Some((BuiltIn::Nick, "Ally")));
        assert_eq!(asked("/shrugs"), None);
        assert_eq!(asked("/mention"), None);
        assert_eq!(asked("shrug"), None);
        assert_eq!(asked("/tts line\nnext"), Some((BuiltIn::Tts, "line\nnext")));
    }

    #[test]
    fn each_sends_what_discord_sends() {
        let sent = |command: BuiltIn, text| command.message(text).unwrap();
        assert_eq!(sent(BuiltIn::Shrug, ""), r"¯\\_(ツ)_/¯");
        assert_eq!(sent(BuiltIn::Shrug, "ok"), r"ok ¯\\_(ツ)_/¯");
        assert_eq!(sent(BuiltIn::TableFlip, "no"), "no (╯°□°)╯︵ ┻━┻");
        assert_eq!(sent(BuiltIn::Unflip, ""), "┬─┬ノ( º _ ºノ)");
        assert_eq!(sent(BuiltIn::Me, "waves"), "_waves_");
        assert_eq!(sent(BuiltIn::Spoiler, "it ends"), "||it ends||");
        assert_eq!(sent(BuiltIn::Tts, "hello"), "hello");
        assert_eq!(BuiltIn::Nick.message("Ally"), None);
    }
}
