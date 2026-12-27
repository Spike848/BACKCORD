//! Blanks in Saved Replies: a Custom Command's text (`compose_plus.rs`) may
//! hold blanks to fill before it goes, `Hi {name}, your order {number} is
//! on its way.` Its `{date}`, `{time}`, `{server}`, `{channel}`, `{me}` and
//! `{name}` fill themselves where there is something to fill them with, what
//! follows the command fills the others in order, `/ship 42 | Monday`, and
//! the window asks for those still open. Off until its switch is on
//! ([`crate::compose_plus::Config::blanks`]); a text with no blank, or with
//! `{text}` alone, is a Custom Command's as ever.

use std::ops::Range;

use crate::compose_plus::{self, LITERAL};

/// The longest name of a blank, in characters: more in braces is text.
const LONGEST_NAME: usize = 32;

/// What fills the blanks that fill themselves; none leaves them to fill.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub date: Option<String>,
    pub time: Option<String>,
    pub server: Option<String>,
    pub channel: Option<String>,
    /// This account's name.
    pub me: Option<String>,
    /// Whoever is being replied to, or the other person of a DM.
    pub name: Option<String>,
}

impl Known {
    fn value(&self, blank: &str) -> Option<&str> {
        match blank {
            "date" => &self.date,
            "time" => &self.time,
            "server" => &self.server,
            "channel" => &self.channel,
            "me" => &self.me,
            "name" => &self.name,
            _ => return None,
        }
        .as_deref()
        .filter(|value| !value.is_empty())
    }
}

/// A saved reply with what was known filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub text: String,
    /// The names of the blanks still to fill, each once, in their order.
    pub open: Vec<String>,
}

impl Filled {
    /// Why it can't go yet: the first blank still open.
    pub fn refusal(&self) -> Option<String> {
        self.open.first().map(|name| refusal(name))
    }
}

/// What Schedule Message says of one with a blank still in it.
pub const UNFILLED: &str = "Fill in the blanks in braces first, or delete them.";

/// What's said of a message with the blank `name` still in it.
pub fn refusal(name: &str) -> String {
    format!("Fill in {{{name}}} first, or delete it.")
}

/// Whether `inside`, between braces, names a blank: words, not code.
fn names_a_blank(inside: &str) -> bool {
    !inside.is_empty()
        && inside.trim() == inside
        && inside.chars().count() <= LONGEST_NAME
        && inside
            .chars()
            .all(|letter| letter.is_alphanumeric() || " _-'?.".contains(letter))
}

/// Where the blanks of `text` are, braces included; none in its code.
pub fn blanks(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(next) = text[at..].find(['`', '{']) {
        let start = at + next;
        if text[start..].starts_with('`') {
            // Code, up to as many backticks again; without them, text.
            let ticks = text[start..].bytes().take_while(|byte| *byte == b'`');
            let after = start + ticks.count();
            let fence = &text[start..after];
            at = text[after..]
                .find(fence)
                .map_or(after, |end| after + end + fence.len());
            continue;
        }
        at = start + 1;
        let inside = &text[at..];
        if let Some(end) = inside.find(['{', '}', '\n'])
            && inside[end..].starts_with('}')
            && names_a_blank(&inside[..end])
        {
            at += end + 1;
            found.push(start..at);
        }
    }
    found
}

/// Where the blanks called one of `names` are in `text`.
pub fn left(text: &str, names: &[String]) -> Vec<Range<usize>> {
    let mut found = blanks(text);
    found.retain(|blank| names.iter().any(|name| *name == text[inner(blank)]));
    found
}

/// The blanks left in `text` of a saved reply it still is, its words there in
/// their order: a draft that came back after a restart.
pub fn still_open(text: &str) -> Vec<String> {
    let open = blanks(text);
    if open.is_empty() {
        return Vec::new();
    }
    compose_plus::with(|config| {
        let commands = if config.blanks {
            &config.commands[..]
        } else {
            &[]
        };
        let mut names: Vec<String> = Vec::new();
        for (_, made) in commands.iter().filter(|(_, made)| still(text, made)) {
            for blank in blanks(made) {
                let name = &made[inner(&blank)];
                let left = open.iter().any(|blank| text[inner(blank)] == *name);
                if left && !names.iter().any(|known| known == name) {
                    names.push(name.to_owned());
                }
            }
        }
        names
    })
}

/// Whether `text` has the words `made` has round its blanks, in order. One
/// of blanks alone is anything, and so counts as nothing.
fn still(text: &str, made: &str) -> bool {
    let places = blanks(made);
    if places.iter().all(|blank| made[inner(blank)] == *"text") {
        return false;
    }
    let ends = places.iter().map(|blank| blank.start).chain([made.len()]);
    let starts = [0].into_iter().chain(places.iter().map(|blank| blank.end));
    let (mut rest, mut words) = (text, false);
    for part in starts.zip(ends).map(|(start, end)| made[start..end].trim()) {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
        words |= part.chars().any(char::is_alphanumeric);
    }
    words
}

/// A blank's name, inside its braces.
pub fn inner(blank: &Range<usize>) -> Range<usize> {
    blank.start + 1..blank.end - 1
}

/// The saved reply `written` asks for, `/name` and what fills it, when the
/// switch is on and its text has a blank besides `{text}`.
pub fn saved(written: &str, known: impl FnOnce() -> Known) -> Option<Filled> {
    let (name, rest) = compose_plus::split_command(written)?;
    let made = compose_plus::with(|config| {
        let commands = config.blanks.then_some(&config.commands)?;
        let (_, made) = commands.iter().find(|(own, _)| *own == name)?;
        Some(made.clone())
    })?;
    if blanks(&made)
        .iter()
        .all(|blank| made[inner(blank)] == *"text")
    {
        return None;
    }
    Some(fill(&made, rest, &known()))
}

/// `made` with what's `known` in its blanks, then `rest` in the others,
/// parted by `|`: a part left empty leaves its blank open, and more parts
/// than blanks stay together in the last. With no blank left to take it,
/// `rest` follows the text, as after any Custom Command.
fn fill(made: &str, rest: &str, known: &Known) -> Filled {
    let places = blanks(made);
    let mut names: Vec<&str> = Vec::new();
    for blank in &places {
        let name = &made[inner(blank)];
        if known.value(name).is_none() && !names.contains(&name) {
            names.push(name);
        }
    }
    let values: Vec<&str> = if rest.is_empty() || names.is_empty() {
        Vec::new()
    } else {
        rest.splitn(names.len(), '|').map(str::trim).collect()
    };
    let given = |name: &str| {
        let at = names.iter().position(|one| *one == name)?;
        values.get(at).copied().filter(|value| !value.is_empty())
    };
    let mut text = String::with_capacity(made.len() + rest.len());
    let mut at = 0;
    for blank in &places {
        let name = &made[inner(blank)];
        text.push_str(&made[at..blank.start]);
        text.push_str(
            known
                .value(name)
                .or_else(|| given(name))
                .unwrap_or(&made[blank.clone()]),
        );
        at = blank.end;
    }
    text.push_str(&made[at..]);
    if names.is_empty() && !rest.is_empty() {
        text.push(' ');
        text.push_str(rest);
    }
    let open = names
        .iter()
        .filter(|name| given(name).is_none())
        .map(|name| (*name).to_owned())
        .collect();
    Filled { text, open }
}

/// The saved replies as Settings lists them, those not finished too: each
/// one's name and text, as [`list`] writes them.
pub fn entries(written: &str) -> Vec<(String, String)> {
    compose_plus::pieces(written)
        .into_iter()
        .filter(|piece| !piece.trim().is_empty())
        .map(|piece| {
            let (name, text) = match piece.find(['=', ':']) {
                Some(at) => (piece[..at].trim(), &piece[at + 1..]),
                None => ("", piece.as_str()),
            };
            let text = text.strip_prefix(' ').unwrap_or(text);
            (
                name.trim_start_matches('/').to_owned(),
                compose_plus::unmarked(text),
            )
        })
        .collect()
}

/// [`entries`] in the words Custom Commands are kept in.
pub fn list(entries: &[(String, String)]) -> String {
    let written: Vec<String> = entries
        .iter()
        .map(|(name, text)| {
            let text = text
                .replace(['\r', LITERAL], "")
                // A backslash and an n typed, as in C:\new, stay two letters.
                .replace("\\n", &format!("\\{LITERAL}n"))
                .replace('\n', "\\n")
                .replace(';', &format!("{LITERAL};"));
            format!("{name} = {text}")
        })
        .collect();
    written.join("; ")
}

/// `typed` as a saved reply may be called: one word, without the signs that
/// part one from the next.
pub fn clean_name(typed: &str) -> String {
    typed
        .chars()
        .filter(|letter| !letter.is_whitespace() && !"/=:;\\".contains(*letter))
        .collect::<String>()
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose_plus::{Config, parse_commands, set};

    fn names(text: &str) -> Vec<&str> {
        blanks(text)
            .iter()
            .map(|blank| &text[inner(blank)])
            .collect()
    }

    #[test]
    fn blanks_are_words_in_braces_outside_code() {
        assert_eq!(
            names("Hi {name}, order {order number}."),
            ["name", "order number"]
        );
        assert_eq!(names("perché {città}?"), ["città"]);
        assert!(names("{} { a } {\"a\": 1} {a\nb} {open").is_empty());
        assert_eq!(names("`{a}` {b} ```{c}``` {d}"), ["b", "d"]);
        assert_eq!(names("one ` tick {a} {{b}}"), ["a", "b"]);
        assert!(names(&format!("{{{}}}", "x".repeat(33))).is_empty());
    }

    #[test]
    fn what_follows_the_command_fills_the_blanks_in_order() {
        let made = "Hi {who}, {what} ships {day}. Bye {who}";
        let none = Known::default();
        let filled = fill(made, "Ann | 42 | Monday", &none);
        assert_eq!(filled.text, "Hi Ann, 42 ships Monday. Bye Ann");
        assert!(filled.open.is_empty() && filled.refusal().is_none());
        let filled = fill(made, "Ann | | Monday", &none);
        assert_eq!(filled.text, "Hi Ann, {what} ships Monday. Bye Ann");
        assert_eq!(filled.open, ["what"]);
        assert_eq!(
            filled.refusal().as_deref(),
            Some("Fill in {what} first, or delete it.")
        );
        let filled = fill("{a} {b}", "1 | 2 | 3", &none);
        assert_eq!(filled.text, "1 2 | 3", "what's over stays in the last");
        assert_eq!(fill(made, "", &none).open, ["who", "what", "day"]);
    }

    #[test]
    fn some_blanks_fill_themselves_and_ask_when_they_cant() {
        let known = Known {
            server: Some("Den".into()),
            ..Known::default()
        };
        let filled = fill("{server}: hi {name}", "", &known);
        assert_eq!(filled.text, "Den: hi {name}");
        assert_eq!(filled.open, ["name"]);
        let filled = fill("Welcome to {server}!", "friend", &known);
        assert_eq!(filled.text, "Welcome to Den! friend");
        assert!(filled.open.is_empty());
    }

    #[test]
    fn only_named_blanks_with_the_switch_on_are_saved_replies() {
        let commands = parse_commands("ship = Order {number}; hi = Hello; sig = -- {text}");
        set(Config {
            commands: commands.clone(),
            ..Config::default()
        });
        assert_eq!(saved("/ship 4", Known::default), None, "off");
        assert_eq!(
            compose_plus::command("/ship 4").as_deref(),
            Some("Order {number} 4")
        );
        set(Config {
            commands,
            blanks: true,
            ..Config::default()
        });
        let filled = saved("/SHIP 4", Known::default).expect("a saved reply");
        assert_eq!(filled.text, "Order 4");
        assert_eq!(saved("/hi", Known::default), None);
        assert_eq!(saved("/sig me", Known::default), None);
        assert_eq!(saved("ship", Known::default), None);
        set(Config::default());
    }

    #[test]
    fn a_draft_that_came_back_still_knows_its_blanks() {
        let config = |blanks| Config {
            commands: parse_commands("ship = Hi {who}, {what} ships {day}.; any = {a} {b}"),
            blanks,
            ..Config::default()
        };
        set(config(false));
        assert!(still_open("Hi Ann, {what} ships {day}.").is_empty(), "off");
        set(config(true));
        assert_eq!(
            still_open("Note: Hi Ann, {what} ships {day}. Bye"),
            ["what", "day"]
        );
        assert!(still_open("Hi Ann, it ships today.").is_empty());
        assert!(still_open("my own {what}").is_empty());
        assert!(
            still_open("{a} and {b}").is_empty(),
            "no words to know it by"
        );
        set(Config::default());
    }

    #[test]
    fn the_list_reads_back_what_it_writes() {
        let kept = vec![
            ("ship".to_owned(), "Hi {who};\nit's = here: 1".to_owned()),
            (String::new(), String::new()),
            ("path".to_owned(), "ends in a space ".to_owned()),
        ];
        let written = list(&kept);
        assert_eq!(entries(&written), kept);
        let read = parse_commands(&written);
        assert_eq!(read.len(), 2, "one without a name isn't a command");
        assert_eq!(read[0], kept[0]);
        assert_eq!(entries(&list(&[(String::new(), String::new())])).len(), 1);
        let slash = [
            ("a".to_owned(), "C:\\".to_owned()),
            ("b".to_owned(), "C:\\new;\\\n\\;".to_owned()),
        ];
        assert_eq!(entries(&list(&slash)), slash);
        assert_eq!(parse_commands(&list(&slash)), slash);
        // Written by hand, a backslash before a semicolon parts as ever.
        assert_eq!(parse_commands("dir = C:\\; brb = Back").len(), 2);
        // As it was written by hand.
        assert_eq!(
            entries("hi = Hello; /brb: Back"),
            [
                ("hi".to_owned(), "Hello".to_owned()),
                ("brb".to_owned(), "Back".to_owned())
            ]
        );
        assert_eq!(clean_name("/My Reply;"), "myreply");
    }
}
