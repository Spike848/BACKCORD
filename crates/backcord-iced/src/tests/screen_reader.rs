//! What a screen reader is told of: every button that shows a sign alone has
//! a name, and new messages are read when asked for.
//!
//! iced has no accessibility tree, so a button is known by the words of its
//! wrapper (`widgets::press`). The first two tests read the window's and the
//! kit's sources for a button without one, or with an empty one; no reader
//! runs in any of them.

use std::{path::Path, sync::Arc};

use backcord_core::chat::ChatMessage;

use super::{change, keyed, preview, shows};
use crate::{
    app::{App, Message},
    timeline::keys::new_words,
    widgets::press::Role,
};

/// The buttons that show a sign alone and aren't wrapped, by their file and
/// how many, and why that's right.
const UNWRAPPED: &[(&str, usize, &str)] = &[
    (
        "backcord-iced-kit/src/form.rs",
        1,
        "a permission's three are one choice to the keys, wrapped as a row",
    ),
    (
        "backcord-iced/src/picker/kit.rs",
        1,
        "the picker lights its own tiles by key, and tells them (tell_lit), \
         and wraps the star of the one lit",
    ),
    ("backcord-iced/src/picker/gifs.rs", 1, "as the picker's"),
    ("backcord-iced/src/picker/emoji.rs", 1, "as the picker's"),
];

/// The empty names, by their file and how many, and why.
const EMPTY: &[(&str, usize, &str)] = &[(
    "backcord-iced-kit/src/form.rs",
    1,
    "a switch alone is told by the words before it",
)];

/// A source: as written, and as long with its comments and what its strings
/// hold blanked, so a bracket or a word found in it is code.
struct Source {
    name: String,
    text: String,
    code: String,
}

/// `text` with its comments, characters and strings' insides as spaces, and
/// so is whatever isn't ASCII: each byte stays where it was.
fn blanked(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut code: Vec<u8> = bytes
        .iter()
        .map(|byte| if byte.is_ascii() { *byte } else { b' ' })
        .collect();
    let mut blank = |from: usize, to: usize| {
        for byte in &mut code[from..to] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    };
    let end = bytes.len();
    let find = |from: usize, wanted: &str| {
        text.get(from..)
            .and_then(|rest| rest.find(wanted))
            .map_or(end, |at| from + at)
    };
    let mut at = 0;
    while at < end {
        let named = at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                let stop = find(at, "\n");
                blank(at, stop);
                at = stop;
            }
            b'r' if !named && matches!(bytes.get(at + 1), Some(b'"' | b'#')) => {
                let hashes = bytes[at + 1..].iter().take_while(|byte| **byte == b'#');
                let hashes = hashes.count();
                if bytes.get(at + 1 + hashes) == Some(&b'"') {
                    let close = format!("\"{}", "#".repeat(hashes));
                    let stop = (find(at + 2 + hashes, &close) + close.len()).min(end);
                    blank(at, stop);
                    at = stop;
                } else {
                    at += 1;
                }
            }
            b'"' => {
                let mut stop = at + 1;
                while stop < end && bytes[stop] != b'"' {
                    stop += if bytes[stop] == b'\\' { 2 } else { 1 };
                }
                let stop = stop.min(end);
                blank(at + 1, stop);
                at = stop + 1;
            }
            b'\'' => {
                // A character, not a lifetime.
                let mut rest = text[at + 1..].chars();
                let stop = match rest.next() {
                    Some('\\') => Some(find(at + 3, "'")),
                    Some(one) if rest.next() == Some('\'') => Some(at + 1 + one.len_utf8()),
                    _ => None,
                };
                match stop {
                    Some(stop) => {
                        blank(at, (stop + 1).min(end));
                        at = stop + 1;
                    }
                    None => at += 1,
                }
            }
            _ => at += 1,
        }
    }
    String::from_utf8(code).expect("ASCII")
}

/// Where the bracket opened at `open` closes.
fn closes(code: &str, open: usize) -> usize {
    let mut depth = 0;
    for (at, byte) in code.bytes().enumerate().skip(open) {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return at;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// The name at the end of `code`, past a turbofish; empty for none.
fn last_name(code: &str) -> &str {
    let code = if code.ends_with('>') {
        code.rfind("::<").map_or(code, |at| &code[..at])
    } else {
        code
    };
    let begins = code
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |at| at + 1);
    &code[begins..]
}

/// The name `code` begins with.
fn first_name(code: &str) -> &str {
    let ends = code
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(code.len());
    &code[..ends]
}

fn has_word(code: &str, word: &str) -> bool {
    code.match_indices(word).any(|(at, _)| {
        first_name(&code[at..]) == word && last_name(&code[..at + word.len()]) == word
    })
}

/// The calls in `code`: each one's name, where it begins and its bracket.
fn calls(code: &str) -> impl Iterator<Item = (&str, usize, usize)> {
    code.match_indices('(').filter_map(move |(open, _)| {
        let name = last_name(&code[..open]);
        let begins = code[..open].rfind(name)?;
        let made = !name.is_empty() && !code[..begins].ends_with("fn ");
        made.then_some((name, begins, open))
    })
}

/// Whether the methods called on what ends before `at` have `by_keys`.
fn by_keys_after(code: &str, mut at: usize) -> bool {
    loop {
        let rest = code[at..].trim_start_matches(|c: char| c.is_whitespace() || c == '?');
        let Some(method) = rest.strip_prefix('.') else {
            return false;
        };
        let name = first_name(method);
        if matches!(name, "by_keys" | "by_keys_as") {
            return true;
        }
        let after = code.len() - method.len() + name.len();
        let bracket = code[after..].find(|c: char| !c.is_whitespace());
        at = match bracket.map(|gap| after + gap) {
            Some(open) if code[open..].starts_with('(') => closes(code, open) + 1,
            Some(open) if code[open..].starts_with("::<") => match code[open..].find('(') {
                Some(to) => closes(code, open + to) + 1,
                None => return false,
            },
            _ => after,
        };
    }
}

/// The function `at` is in: where it begins and ends.
fn function(code: &str, at: usize) -> (usize, usize) {
    let mut begins = 0;
    let mut line_at = 0;
    for line in code[..at].split_inclusive('\n') {
        let line_is = line.trim_start();
        if line_is.starts_with("fn ")
            || line_is.starts_with("const fn ")
            || (line_is.starts_with("pub") && line_is.contains(" fn "))
        {
            begins = line_at;
        }
        line_at += line.len();
    }
    let ends = code[begins..]
        .find("{\n")
        .map_or(code.len(), |open| closes(code, begins + open));
    (begins, ends)
}

/// The names `code` binds with `let`, and where.
fn bound(code: &str) -> Vec<(&str, usize)> {
    code.match_indices("let ")
        .filter_map(|(at, bind)| {
            let rest = &code[at + bind.len()..];
            let rest = rest.strip_prefix("mut ").unwrap_or(rest);
            let name = first_name(rest);
            let after = rest[name.len()..].trim_start();
            (!name.is_empty() && after.starts_with(['=', ':'])).then_some((name, at))
        })
        .collect()
}

/// What gives a button its name.
const WRAPPERS: [&str; 4] = ["key_button", "key_row", "click", "wrap"];

impl Source {
    /// Whether `from..to` has a string that's a sign or two and no word.
    fn has_sign(&self, from: usize, to: usize) -> bool {
        let quotes: Vec<usize> = self.code[from..to]
            .match_indices('"')
            .map(|(at, _)| from + at)
            .collect();
        quotes.chunks_exact(2).any(|pair| {
            let said = &self.text[pair[0] + 1..pair[1]];
            (1..=2).contains(&said.chars().count())
                && !said
                    .chars()
                    .any(|c| c.is_alphanumeric() || c.is_whitespace() || c == '{')
        })
    }

    /// Whether the button whose bracket is `open` shows an icon or a sign
    /// and no words.
    fn shows_a_sign(&self, open: usize) -> bool {
        let (mut from, mut to) = (open + 1, closes(&self.code, open));
        let shown = self.code[from..to].trim();
        if !shown.is_empty() && first_name(shown) == shown {
            // Made before it.
            let (begins, _) = function(&self.code, open);
            let made = bound(&self.code[begins..open]);
            if let Some((_, at)) = made.iter().rfind(|(name, _)| *name == shown) {
                from = begins + at;
                to = self.code[from..].find(";\n").map_or(to, |ends| from + ends);
            }
        }
        let code = &self.code[from..to];
        if code.contains("text(") && self.has_sign(from, to) {
            return true;
        }
        let drawn = ["glyph", "face_view", "icon"]
            .iter()
            .any(|name| calls(code).any(|(called, ..)| called == *name))
            || code.contains("Pic::");
        let words = [
            "elide",
            "text",
            "words",
            "name",
            "label",
            "title",
            "rich_text",
            "span",
        ];
        drawn && !words.iter().any(|word| has_word(code, word))
    }

    /// Whether the button at `begins` whose bracket is `open` is wrapped with
    /// a name, there or once bound.
    fn wrapped(&self, begins: usize, open: usize) -> bool {
        let code = &self.code;
        let (function_at, function_end) = function(code, open);
        let ends = closes(code, open);
        if by_keys_after(code, ends + 1) {
            return true;
        }
        // What it's inside.
        let mut depth = 0;
        for (at, byte) in code
            .bytes()
            .enumerate()
            .take(begins)
            .skip(function_at)
            .rev()
        {
            match byte {
                b')' | b']' | b'}' => depth += 1,
                b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
                b'(' if WRAPPERS.contains(&last_name(&code[..at]))
                    || by_keys_after(code, closes(code, at) + 1) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        let Some((name, _)) = bound(&code[function_at..begins]).pop() else {
            return false;
        };
        let rest = &code[ends..function_end.max(ends)];
        rest.match_indices(name)
            .any(|(at, _)| first_name(&rest[at..]) == name && by_keys_after(rest, at + name.len()))
            || calls(rest).any(|(called, _, open)| {
                WRAPPERS.contains(&called) && has_word(&rest[open..closes(rest, open)], name)
            })
    }

    /// The arguments of the call whose bracket is `open`.
    fn arguments(&self, open: usize) -> Vec<(usize, usize)> {
        let ends = closes(&self.code, open);
        let (mut depth, mut from, mut found) = (0, open + 1, Vec::new());
        for (at, byte) in self.code.bytes().enumerate().take(ends).skip(open + 1) {
            match byte {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    found.push((from, at));
                    from = at + 1;
                }
                _ => {}
            }
        }
        found.push((from, ends));
        found
    }

    fn line(&self, at: usize) -> usize {
        self.text[..at].matches('\n').count() + 1
    }
}

/// Where a call that makes a named button has its name.
fn name_place(called: &str) -> Option<usize> {
    match called {
        "key_button" | "key_row" | "by_keys" | "by_keys_as" | "press" | "click" => Some(0),
        "icon_button" | "round_button" | "call_button" | "dock_button" | "dock_stop_button"
        | "action" => Some(1),
        "face_button" => Some(2),
        _ => None,
    }
}

/// The buttons of `source` that show a sign and have no wrapper, by line.
fn unwrapped(source: &Source) -> Vec<usize> {
    calls(&source.code)
        .filter(|(called, begins, open)| {
            matches!(*called, "button" | "mouse_area")
                && !source.code[..*begins].ends_with('.')
                && source.shows_a_sign(*open)
                && !source.wrapped(*begins, *open)
        })
        .map(|(_, begins, _)| source.line(begins))
        .collect()
}

/// The buttons of `source` whose name is empty, at least at times, or for an
/// `action` a sign, with no other said (`Action::said`).
fn unnamed(source: &Source) -> Vec<usize> {
    calls(&source.code)
        .filter(|(called, _, open)| {
            let Some(place) = name_place(called) else {
                return false;
            };
            let Some(&(from, to)) = source.arguments(*open).get(place) else {
                return false;
            };
            let empty = source.text[from..to].contains("\"\"");
            if *called != "action" {
                return empty;
            }
            let after = closes(&source.code, *open) + 1;
            let said = source.code[after..].trim_start().starts_with(".said(");
            (empty || source.has_sign(from, to)) && !said
        })
        .map(|(_, begins, _)| source.line(begins))
        .collect()
}

fn source(name: &str, text: &str) -> Source {
    let text = text.replace("\r\n", "\n");
    let mut code = blanked(&text);
    // Its own tests aren't in the window.
    if let Some(at) = text.find("#[cfg(test)]\nmod ") {
        code.truncate(at);
    }
    Source {
        name: name.to_owned(),
        text,
        code,
    }
}

/// The window's and the kit's sources but their tests.
fn sources() -> Vec<Source> {
    fn walk(folder: &Path, name: &str, found: &mut Vec<Source>) {
        for entry in std::fs::read_dir(folder).expect("the sources").flatten() {
            let path = entry.path();
            let file = entry.file_name().to_string_lossy().into_owned();
            let name = format!("{name}/{file}");
            if path.is_dir() {
                if file != "tests" {
                    walk(&path, &name, found);
                }
            } else if file.ends_with(".rs") && file != "tests.rs" {
                let text = std::fs::read_to_string(&path).expect("a source");
                found.push(source(&name, &text));
            }
        }
    }
    let mut found = Vec::new();
    for name in ["backcord-iced", "backcord-iced-kit"] {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(name)
            .join("src");
        walk(&folder, &format!("{name}/src"), &mut found);
    }
    found
}

/// What `find` finds past what `known` allows, by file and lines.
fn past(known: &[(&str, usize, &str)], find: fn(&Source) -> Vec<usize>) -> Vec<String> {
    sources()
        .iter()
        .filter_map(|source| {
            let lines = find(source);
            let allowed = known
                .iter()
                .find(|(name, ..)| *name == source.name)
                .map_or(0, |(_, count, _)| *count);
            (lines.len() > allowed).then(|| format!("{}: lines {lines:?}", source.name))
        })
        .collect()
}

#[test]
fn a_button_that_shows_a_sign_alone_has_a_name() {
    let found = past(UNWRAPPED, unwrapped);
    assert!(
        found.is_empty(),
        "end these with .by_keys(words, ring), or use Look::icon_button: {found:#?}"
    );
}

#[test]
fn no_button_has_an_empty_name() {
    let found = past(EMPTY, unnamed);
    assert!(
        found.is_empty(),
        "name these (IconButton::tipped hides a tip, Action::said names a sign): {found:#?}"
    );
}

/// The reading of the sources itself, or it could find nothing for ever.
#[test]
fn a_nameless_button_is_found() {
    let bare = r#"
fn view() {
    // button(look.glyph(Icon::X))
    let close = button(look.glyph(Icon::X, 18, ink).boxed(28)).on_press(Close);
    let sign = button(text("×").size(16)).on_press(Close);
    row![close, sign, button(row![look.glyph(Icon::X, 18, ink), text("Close")])]
}
"#;
    assert_eq!(unwrapped(&source("bare", bare)), [4, 5]);
    let named = r#"
fn view<'a>() {
    let close = button(look.glyph(Icon::X, 18, ink)).on_press(Close).by_keys("Close", ink);
    let other = button(text("×").size(16)).on_press(Close);
    let other = key_button("Close", ink, 4.0, Some(Close), other);
    let last = tooltip(key_button("(", ink, 4.0, None, button(look.glyph(icon, 18, ink))), ')');
}
"#;
    assert_eq!(unwrapped(&source("named", named)), [0; 0]);
    let names = r#"
fn view() {
    look.icon_button(Icon::X, "", message);
    look.icon_button::<Message>(Icon::X, if open { "" } else { tr("More") }, message);
    look.icon_button(Icon::X, tr("More"), message(String::new(), "")).tipped(!open);
    action(theme, "+", Kind::Plain, message);
    action(theme, "+", Kind::Plain, message).said("More");
    action(theme, tr("Save"), Kind::Plain, message);
}
"#;
    assert_eq!(unnamed(&source("names", names)), [3, 4, 6]);
}

/// The controls of `app`'s window that would be told by their role alone.
fn told_by_role(app: &App) -> Vec<Role> {
    let met = keyed(app);
    assert!(!met.is_empty(), "the window has controls");
    met.into_iter()
        .filter(|(words, role, _)| {
            // The words before a switch, a choice or a list say what it is.
            words.trim().is_empty()
                && !matches!(
                    role,
                    Role::Switch(_) | Role::Choice { .. } | Role::List { .. }
                )
        })
        .map(|(_, role, _)| role)
        .collect()
}

#[test]
fn the_windows_controls_have_their_names() {
    use crate::settings::{Event, Section};
    let (mut app, _folder) = preview();
    // With the hover bar of the message the keys are on.
    let _ = crate::timeline::keys::step_into_messages(&mut app);
    let nameless = told_by_role(&app);
    assert!(nameless.is_empty(), "a channel: {nameless:?}");
    for section in [Section::Accessibility, Section::Voice, Section::Appearance] {
        let _ = app.update(Message::Settings(Event::Open(section)));
        let _ = app.sync();
        let nameless = told_by_role(&app);
        assert!(nameless.is_empty(), "{section:?}: {nameless:?}");
    }
}

/// Puts messages of `came`, each an id, whether it's this account's and its
/// words, in the open conversation, and gives those that were there.
fn put(app: &mut App, came: &[(&str, bool, &str)]) -> Vec<Arc<ChatMessage>> {
    let before = app.timeline.messages.to_vec();
    change(app, |state| {
        state.messages = Arc::new(
            came.iter()
                .map(|(id, own, body)| {
                    Arc::new(ChatMessage {
                        id: (*id).into(),
                        item: format!("e:{id}"),
                        author: "Riley".into(),
                        own: *own,
                        body: (*body).into(),
                        timestamp: 1,
                        ..Default::default()
                    })
                })
                .collect(),
        );
    });
    before
}

#[test]
fn new_messages_are_read_but_not_ones_own_nor_old_ones() {
    let (mut app, _folder) = preview();
    let _ = put(&mut app, &[("1", false, "first")]);
    let old = put(&mut app, &[("1", false, "first"), ("2", false, "second")]);
    let words = new_words(&app, &old).expect("one came");
    assert!(words.starts_with("Riley, "), "{words}");
    assert!(
        words.contains("second") && !words.contains("first"),
        "{words}"
    );
    // One's own, still being sent, stays under what comes before it's out.
    let sent = [
        ("1", false, "first"),
        ("2", false, "second"),
        ("9", true, "mine"),
    ];
    let old = put(&mut app, &sent);
    assert_eq!(new_words(&app, &old), None, "one's own");
    let old = put(
        &mut app,
        &[sent[0], sent[1], ("3", false, "third"), sent[2]],
    );
    let words = new_words(&app, &old).expect("one came");
    assert!(
        words.contains("third") && !words.contains("mine"),
        "{words}"
    );
    // Earlier ones that load above, and one deleted, are no news.
    let old = put(
        &mut app,
        &[("0", false, "zeroth"), sent[0], sent[1], ("3", false, "3")],
    );
    assert_eq!(new_words(&app, &old), None, "loaded above");
    let old = put(&mut app, &sent[..2]);
    assert_eq!(new_words(&app, &old), None, "deleted");
    let old = put(&mut app, &[("70", false, "elsewhere")]);
    assert_eq!(new_words(&app, &old), None, "another page of it");
}

#[test]
fn many_new_messages_are_counted_and_the_last_read() {
    let (mut app, _folder) = preview();
    let all = [
        ("1", false, "first"),
        ("2", false, "second"),
        ("3", false, "third"),
        ("4", false, "fourth"),
        ("5", false, "fifth"),
    ];
    let _ = put(&mut app, &all[..1]);
    let old = put(&mut app, &all);
    let words = new_words(&app, &old).expect("four came");
    assert!(words.starts_with("4 new messages. "), "{words}");
    assert!(
        !words.contains("second") && words.contains("third") && words.contains("fifth"),
        "{words}"
    );
}

#[test]
fn a_muted_conversation_and_a_blocked_person_are_not_read() {
    let (mut app, _folder) = preview();
    let _ = put(&mut app, &[("1", false, "first")]);
    let old = put(&mut app, &[("1", false, "first"), ("2", false, "second")]);
    assert!(new_words(&app, &old).is_some());
    change(&mut app, |state| {
        let last = Arc::make_mut(&mut state.messages);
        Arc::make_mut(last.last_mut().expect("a message")).blocked = true;
    });
    assert_eq!(new_words(&app, &old), None, "blocked");
    let _ = put(&mut app, &[("1", false, "first")]);
    let old = put(&mut app, &[("1", false, "first"), ("3", false, "third")]);
    assert!(new_words(&app, &old).is_some());
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.muted = true;
        }
    });
    assert_eq!(new_words(&app, &old), None, "muted");
}

#[test]
fn a_muted_servers_conversation_is_not_read() {
    let (mut app, _folder) = preview();
    let _ = put(&mut app, &[("1", false, "first")]);
    let old = put(&mut app, &[("1", false, "first"), ("2", false, "second")]);
    let mute = |app: &mut App, id: &str| {
        change(app, |state| {
            for server in state.servers.iter_mut().map(Arc::make_mut) {
                server.muted = server.id == id;
            }
        });
    };
    mute(&mut app, "coop");
    assert!(new_words(&app, &old).is_some(), "another server is muted");
    mute(&mut app, "friends");
    assert_eq!(new_words(&app, &old), None, "its server is muted");

    // A Discord channel goes by its own server, from the Favorites too.
    let (mut app, _folder) = super::writing::in_general(0);
    let _ = put(&mut app, &[("1", false, "first")]);
    let old = put(&mut app, &[("1", false, "first"), ("2", false, "second")]);
    app.client.app.state.navigation = backcord_core::application::Navigation::Favorites;
    assert!(new_words(&app, &old).is_some());
    mute(&mut app, "discord:10");
    assert_eq!(new_words(&app, &old), None, "muted, from the Favorites");
}

/// Password Protect's lock shows in place of the messages: none is read.
#[test]
fn a_locked_places_new_messages_are_not_read() {
    let (mut app, _folder) = preview();
    let _ = put(&mut app, &[("1", false, "first")]);
    let old = put(&mut app, &[("1", false, "first"), ("2", false, "second")]);
    let prefs = &mut app.layout.prefs;
    prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    prefs.look_on.insert("password_protect".into(), true);
    prefs
        .look_text
        .insert("locked_places".into(), "elsewhere".into());
    assert!(new_words(&app, &old).is_some(), "another place is locked");
    let prefs = &mut app.layout.prefs;
    prefs
        .look_text
        .insert("locked_places".into(), "general".into());
    assert_eq!(new_words(&app, &old), None, "locked");
}

/// Nor while a channel asks first, for its age restriction or its spoiler.
#[test]
fn a_gated_channels_new_messages_are_not_read() {
    use backcord_core::application::{Action, Navigation};
    for spoiler in [false, true] {
        let (mut app, _folder) = super::server::discord_server(0, |server, _| {
            server.text_channels[0].nsfw = !spoiler;
            server.text_channels[0].spoiler = spoiler;
        });
        app.client
            .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
        app.client
            .dispatch(Action::SelectRoom("discord:10:11".into()));
        let _ = app.sync();
        let _ = put(&mut app, &[("1", false, "first")]);
        let old = put(&mut app, &[("1", false, "first"), ("2", false, "second")]);
        assert_eq!(new_words(&app, &old), None, "spoiler: {spoiler}");
        let _ = crate::age_gate::update(&mut app, crate::age_gate::Event::Continue);
        assert!(new_words(&app, &old).is_some(), "let show: {spoiler}");
    }
}

/// A channel opens on the page kept on disk, and Discord's newest follows:
/// what that brings was there already. What comes after it is read, and so
/// is what a connection that comes back brings.
#[test]
fn what_was_there_as_a_channel_opened_is_not_read() {
    use crate::timeline::keys::TOLD;
    use backcord_core::chat::{Direction, Event, History};
    const ROOM: &str = "discord:10:11";
    fn page(app: &mut App, ids: std::ops::RangeInclusive<u64>) {
        app.client.apply(Event::Timeline {
            room: ROOM.into(),
            messages: ids
                .map(|id| {
                    Arc::new(ChatMessage {
                        id: format!("d:{id}"),
                        item: format!("d:{id}"),
                        author: "Riley".into(),
                        body: format!("words {id}"),
                        timestamp: 1,
                        ..Default::default()
                    })
                })
                .collect(),
        });
    }
    fn newest(app: &mut App, history: History) {
        app.client.apply(Event::HistoryLoaded {
            room: ROOM.into(),
            direction: Direction::Latest,
            history,
        });
    }
    let loaded = History::Loaded {
        start: false,
        present: true,
    };
    // The newest page and word of it in one sync, or in two.
    for together in [true, false] {
        let (mut app, _folder) = super::writing::in_general(0);
        app.layout.prefs.read_new_messages = true;
        TOLD.take();
        page(&mut app, 101..=103);
        let _ = app.sync();
        newest(&mut app, History::Failed);
        let _ = app.sync();
        page(&mut app, 101..=110);
        if !together {
            let _ = app.sync();
        }
        newest(&mut app, loaded);
        let _ = app.sync();
        assert!(TOLD.take().is_empty(), "the backlog, together: {together}");

        page(&mut app, 101..=111);
        let _ = app.sync();
        let told = TOLD.take();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("words 111"), "{told:?}");

        // Back after a while offline.
        page(&mut app, 101..=116);
        newest(&mut app, loaded);
        let _ = app.sync();
        let told = TOLD.take();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].starts_with("5 new messages. "), "{told:?}");
    }
}

/// Off until turned on, and kept.
#[test]
fn reading_new_messages_is_off_until_turned_on() {
    use crate::settings::{Event, Pref, Section, accessibility::Setting};
    let (mut app, _folder) = preview();
    assert!(!app.layout.prefs.read_new_messages);
    let _ = app.update(Message::Settings(Event::Open(Section::Accessibility)));
    super::settings::tall(&mut app);
    assert!(shows(&app, "Read new messages to a screen reader"));
    let on = Pref::Access(Setting::ReadNewMessages(true));
    let _ = app.update(Message::Settings(Event::Pref(on)));
    assert!(app.layout.prefs.read_new_messages);
    let _ = app.update(Message::Settings(Event::ResetPage(Section::Accessibility)));
    assert!(!app.layout.prefs.read_new_messages);
}
