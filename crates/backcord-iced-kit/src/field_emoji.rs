//! Custom emoji in a field: shown as their pictures while being written,
//! not as text. The editor holds one placeholder character for each, from
//! Unicode's plane 15 private use, which the blank font gives the room of a
//! picture; the field draws the picture there. Everything outside the field
//! sees Discord's own form, `<:name:id>` or `<a:name:id>`, so what's typed,
//! copied, kept and sent names exactly the emoji picked, even among several
//! of one name.

use std::sync::Mutex;

/// The first placeholder, and how many there are: the blank font's range.
const FIRST: u32 = 0xF0000;
const MOST: usize = 0x1000;

/// The emoji each placeholder stands for, in Discord's form: one entry per
/// emoji for as long as the client runs, so drafts, their undo steps and
/// selections stay true.
static KNOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// An emoji a field holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emoji {
    pub name: String,
    pub id: String,
    pub animated: bool,
}

impl Emoji {
    /// The emoji `text` starts with in Discord's form, and its length.
    fn parse(text: &str) -> Option<(Self, usize)> {
        let (animated, rest) = match text.strip_prefix("<a:") {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix("<:")?),
        };
        let (name, rest) = rest.split_once(':')?;
        let (id, _) = rest.split_once('>')?;
        let named = !name.is_empty()
            && name.len() <= 64
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        let numbered = !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit());
        let length = 3 + usize::from(animated) + name.len() + id.len() + 1;
        (named && numbered).then(|| {
            let emoji = Self {
                name: name.to_owned(),
                id: id.to_owned(),
                animated,
            };
            (emoji, length)
        })
    }
}

/// The placeholder for the emoji written `form`, if there's one to give.
fn placeholder(form: &str) -> Option<char> {
    let mut known = KNOWN.lock().expect("field emoji");
    let at = match known.iter().position(|kept| kept == form) {
        Some(at) => at,
        None if known.len() < MOST => {
            known.push(form.to_owned());
            known.len() - 1
        }
        None => return None,
    };
    char::from_u32(FIRST + at as u32)
}

/// What the placeholder `c` stands for, in Discord's form.
fn form(c: char) -> Option<String> {
    let at = u32::from(c).checked_sub(FIRST)? as usize;
    KNOWN.lock().expect("field emoji").get(at).cloned()
}

/// Whether `c` is in the placeholders' range.
pub fn is_placeholder(c: char) -> bool {
    (FIRST..FIRST + MOST as u32).contains(&u32::from(c))
}

/// The emoji the placeholder `c` stands for.
pub fn of(c: char) -> Option<Emoji> {
    Emoji::parse(&form(c)?).map(|(emoji, _)| emoji)
}

/// `text` as the editor holds it: each emoji in Discord's form as its
/// placeholder.
pub fn collapse(text: &str) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match Emoji::parse(rest)
            .and_then(|(_, length)| Some((placeholder(&rest[..length])?, length)))
        {
            Some((c, length)) => {
                out.push(c);
                rest = &rest[length..];
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The editor's `held` text as everything else reads it.
pub fn expand(held: &str) -> String {
    let mut out = String::with_capacity(held.len());
    for c in held.chars() {
        match form(c) {
            Some(form) => out.push_str(&form),
            None => out.push(c),
        }
    }
    out
}

/// The byte offset in [`expand`]ed text of the offset `at` in `held`.
pub fn outward(held: &str, at: usize) -> usize {
    held.char_indices()
        .take_while(|(start, _)| *start < at)
        .map(|(_, c)| form(c).map_or(c.len_utf8(), |form| form.len()))
        .sum()
}

/// The byte offset in `held` of the offset `at` in its [`expand`]ed text;
/// one within an emoji's form goes after the emoji.
pub fn inward(held: &str, at: usize) -> usize {
    let mut outside = 0;
    for (start, c) in held.char_indices() {
        if outside >= at {
            return start;
        }
        outside += form(c).map_or(c.len_utf8(), |form| form.len());
    }
    held.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_become_one_character_each_and_back() {
        let text = "a <:pog:12> b <a:party:34> <3 <:no:pe>";
        let held = collapse(text);
        assert_eq!(expand(&held), text);
        assert_eq!(held.chars().count(), "a X b X <3 <:no:pe>".chars().count());
        let first = held.chars().nth(2).expect("a placeholder");
        assert_eq!(of(first).expect("an emoji").id, "12");
        // Offsets go both ways, either side of an emoji.
        let after = 2 + first.len_utf8();
        assert_eq!(outward(&held, after), "a <:pog:12>".len());
        assert_eq!(inward(&held, "a <:pog:12>".len()), after);
        assert_eq!(inward(&held, 4), after);
    }
}
