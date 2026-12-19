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

#[test]
fn a_label_reads_as_rust_does() {
    assert_eq!(
        labels(r#"tr("Hi \"you\"") tr(word) attr("x") tr("a\u{2014}b")"#),
        ["Hi \"you\"", "a\u{2014}b"]
    );
}
