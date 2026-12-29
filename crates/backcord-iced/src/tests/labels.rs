//! Every label the window gives `tr` has its Italian in the table: a new
//! one without its line shows in English in the Italian window.

use std::path::Path;

/// The literal labels of `tr("...")` in `text`, unescaped as Rust reads
/// them; those built at run time (`tr(word)`) aren't literals.
fn labels(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("tr(\"") {
        // `tr(` alone, not the end of another name (`attr(`, `str(`).
        let before = rest[..at].chars().next_back();
        rest = &rest[at + 4..];
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let mut label = String::new();
        let mut chars = rest.char_indices();
        let mut whole = false;
        while let Some((index, c)) = chars.next() {
            match c {
                '"' => {
                    whole = rest[index + 1..].trim_start().starts_with(')');
                    rest = &rest[index + 1..];
                    break;
                }
                '\\' => match chars.next().map(|(_, c)| c) {
                    Some('n') => label.push('\n'),
                    Some('u') => {
                        let tail = &rest[index + 2..];
                        let close = tail.find('}').unwrap_or(0);
                        if let Some(c) = u32::from_str_radix(&tail[1..close], 16)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            label.push(c);
                        }
                        for _ in 0..=close {
                            chars.next();
                        }
                    }
                    Some(other) => label.push(other),
                    None => {}
                },
                c => label.push(c),
            }
        }
        if whole {
            found.push(label);
        }
    }
    found
}

fn walk(folder: &Path, missing: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("the sources").flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "tests") {
                walk(&path, missing);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let text = std::fs::read_to_string(&path).expect("a source");
            for label in labels(&text) {
                if !backcord_iced_kit::i18n::known(&label) {
                    missing.push(format!("{}: {label:?}", path.display()));
                }
            }
        }
    }
}

#[test]
fn every_label_has_its_italian() {
    let mut missing = Vec::new();
    for crate_dir in [".", "../backcord-iced-kit"] {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(crate_dir)
            .join("src");
        walk(&src, &mut missing);
    }
    assert!(
        missing.is_empty(),
        "no Italian for:\n{}",
        missing.join("\n")
    );
}

/// "Medium" was "Media" for a level and a size too, and a step of a call's
/// video a "Stage", as one line in the table served every meaning.
#[test]
fn a_word_with_two_meanings_has_a_line_for_each() {
    use backcord_iced_kit::i18n::{italian_here, tr};
    let words = [
        ("Medium", "Media"),
        ("Medium##level", "Medio"),
        ("Medium##size", "Medio"),
        ("Stage", "Stage"),
        ("Stage##step", "Fase"),
        ("Expired", "Scadute"),
        ("Expired##link", "Scaduto"),
        ("Flags", "Bandiere"),
        ("Flags##message", "Flag"),
        ("Clear", "Cancella"),
        ("Clear##see-through", "Trasparente"),
        ("Time", "Ora"),
        ("Time##taken", "Tempo"),
    ];
    for (label, _) in words {
        assert!(!tr(label).contains('#'), "{label} in English");
    }
    let _italian = italian_here();
    for (label, italian) in words {
        assert_eq!(tr(label), italian, "{label}");
    }
    // One without a line shows as the plain one.
    assert_eq!(tr("Medium##of no kind"), "Media");
}

/// What the core says by a name, without a `tr` to be found by.
#[test]
fn what_the_core_says_has_its_italian() {
    assert!(backcord_iced_kit::i18n::known(
        backcord_core::chat::VOICE_DOWN
    ));
}

#[test]
fn a_label_reads_as_rust_does() {
    assert_eq!(
        labels(r#"tr("Hi \"you\"") tr(word) attr("x") tr("a\u{2014}b")"#),
        ["Hi \"you\"", "a\u{2014}b"]
    );
}

/// The templates of `t(format!("..."))` in `text`, as the table writes them: each
/// value a `{}`.
fn templates(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("format!(") {
        let before = rest[..at].trim_end();
        rest = &rest[at + "format!(".len()..];
        // `t(` alone, not the end of another name (`text(`, `print(`).
        let translated = before
            .strip_suffix("t(")
            .is_some_and(|name| !name.ends_with(|c: char| c.is_alphanumeric() || c == '_'));
        let Some(literal) = rest.trim_start().strip_prefix('"') else {
            continue;
        };
        if translated && let Some(template) = template(literal) {
            found.push(template);
        }
    }
    found
}

/// The template that begins after a literal's opening quote, up to its
/// closing one.
fn template(literal: &str) -> Option<String> {
    let mut made = String::new();
    let mut chars = literal.chars().peekable();
    loop {
        match chars.next()? {
            '"' => return Some(made),
            '\\' => match chars.next()? {
                'n' => made.push('\n'),
                'u' => {
                    let code: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                    made.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                // A line that goes on, without the next one's indent.
                '\n' | '\r' => while chars.next_if(|c| c.is_whitespace()).is_some() {},
                other => made.push(other),
            },
            '{' if chars.next_if_eq(&'{').is_none() => {
                chars.by_ref().find(|c| *c == '}')?;
                made.push_str("{}");
            }
            '}' => {
                chars.next();
                made.push('}');
            }
            c => made.push(c),
        }
    }
}

/// Templates with no line of their own: joined from parts that have theirs,
/// or whose words are only known as they're made (a plural's "s", a kind of
/// place), which other lines of the table cover whole.
const JOINED: [&str; 25] = [
    "{} {}",
    "{} {}{}",
    "{} user{}",
    "{} ({})",
    "{}% · {}",
    "{} Volume",
    "{} Device",
    "You're already in {}. Leave it and join {} to watch {}'s stream?{}",
    "You're already in {}. Leave it and join {}?{}",
    "Loading {} messages...",
    "Couldn't load {} messages. Retry",
    "TIME FORMATS FOR <t:{}",
    "{} is {}...",
    "is {}...",
    "Expires in {}{}",
    "Are you sure you want to leave {}? You won't be able to rejoin this {} unless you are re-invited.",
    "Leave {}",
    "{} of {} {} available",
    "{} {} of {} available",
    "Level {} - {} {} of {} available",
    "({} word{})",
    "({} word{}, 1 regex)",
    "({} word{}, {} regexes)",
    "{} {} ago",
    "Showing {} {}",
];

fn walk_templates(folder: &Path, missing: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("the sources").flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "tests") {
                walk_templates(&path, missing);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let text = std::fs::read_to_string(&path).expect("a source");
            for template in templates(&text) {
                if !JOINED.contains(&template.as_str())
                    && !backcord_iced_kit::i18n::known(&template)
                {
                    missing.push(format!("{}: {template:?}", path.display()));
                }
            }
        }
    }
}

#[test]
fn every_template_has_its_italian() {
    let mut missing = Vec::new();
    for crate_dir in [".", "../backcord-iced-kit"] {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(crate_dir)
            .join("src");
        walk_templates(&src, &mut missing);
    }
    assert!(
        missing.is_empty(),
        "no Italian for:\n{}",
        missing.join("\n")
    );
}

#[test]
fn a_template_reads_as_the_table_writes_it() {
    assert_eq!(
        templates(
            r#"t(format!("{name}, button")) text(format!("{x}")) t(format!(
                "{} of {{all}} \"{n:.1}\""
            )) t(format!("a\u{2014}{}", b))"#
        ),
        ["{}, button", "{} of {all} \"{}\"", "a\u{2014}{}"]
    );
}

/// The keys of `text`'s literals that `marked` picks and that neither
/// `tf(` nor `format!(` takes at once, each with its line's number. Every
/// quote is tried as an opening one: what follows a closing one is no key.
fn filled_by_hand(text: &str, marked: impl Fn(&str) -> bool) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices('"') {
        let before = text[..at].trim_end();
        if before.ends_with("tf(") || before.ends_with("format!(") {
            continue;
        }
        if let Some(key) = as_written(&text[at + 1..])
            && key.contains("{}")
            && marked(&key)
        {
            found.push((before.lines().count(), key));
        }
    }
    found
}

/// A literal after its opening quote, unescaped, its `{}`s as they are.
fn as_written(literal: &str) -> Option<String> {
    let mut made = String::new();
    let mut chars = literal.chars().peekable();
    loop {
        match chars.next()? {
            '"' => return Some(made),
            '\\' => match chars.next()? {
                'n' => made.push('\n'),
                'u' => {
                    let code: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                    made.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                '\n' | '\r' => while chars.next_if(|c| c.is_whitespace()).is_some() {},
                other => made.push(other),
            },
            c => made.push(c),
        }
    }
}

/// Whether `key`'s Italian has numbered places or forms ("{0}",
/// "{0#ora|ore}"), which only `t` and `tf` can fill.
fn numbered(key: &str) -> bool {
    // A key itself gives its line, unfilled.
    backcord_iced_kit::i18n::known(key)
        && ["{0", "{1"]
            .iter()
            .any(|place| backcord_iced_kit::i18n::t(key).contains(place))
}

fn walk_filled(folder: &Path, found: &mut Vec<String>) {
    /// Keys that reach `tf` or `format!` by a name, looked at one by one:
    /// `message/reaction_chips.rs` and `composer.rs` pick a line for `tf`.
    const LATER: [&str; 7] = [
        "{} reacted by {}",
        "{} reacted by {} and {}",
        "{} reacted by {}, {}, and {}",
        "{} reacted by {}, {}, {}, and {}",
        "{} hours",
        "{} minutes",
        "{} seconds",
    ];
    for entry in std::fs::read_dir(folder).expect("the sources").flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "tests" {
                walk_filled(&path, found);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && name != "tests.rs"
            // The lookup itself, whose own tests name keys.
            && name != "i18n.rs"
        {
            let text = std::fs::read_to_string(&path).expect("a source");
            for (line, key) in filled_by_hand(&text, numbered) {
                if !LATER.contains(&key.as_str()) {
                    found.push(format!("{}:{line}: {key:?}", path.display()));
                }
            }
        }
    }
}

/// A line with numbered places given to `tr` and filled by hand
/// (`replace("{}", …)`) would show them: "{0} {0#ora|ore}".
#[test]
fn numbered_lines_are_filled_by_the_table() {
    let _italian = backcord_iced_kit::i18n::italian_here();
    assert!(numbered("{} hours") && !numbered("{} hour"));
    let mut found = Vec::new();
    for crate_dir in [
        ".",
        "../backcord-iced-kit",
        "../backcord-core",
        "../backcord-discord",
    ] {
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(crate_dir)
            .join("src");
        walk_filled(&src, &mut found);
    }
    assert!(
        found.is_empty(),
        "fill these with `tf`, or add them to LATER once looked at:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_line_filled_by_hand_is_found() {
    let text = r#"tf("{} a", w) t(format!(
        "{} b")) tr("{} c").replace("{}", n)
        pick("{} \"d\"") tr("e")"#;
    let keys = |key: &str| key != "{}" && !key.contains('(');
    assert_eq!(
        filled_by_hand(text, keys),
        [(2, "{} c".to_owned()), (3, "{} \"d\"".to_owned())]
    );
}
