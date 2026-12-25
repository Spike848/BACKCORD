//! Code blocks' colours: a small scanner of its own for the languages
//! people paste most, which marks keywords, strings, comments, numbers and
//! a few more by the language a block's fence names, as Discord colours
//! them. It keeps no tables of grammars, so it costs the binary little;
//! a block over MOST bytes or in a language it doesn't know shows plain.

use std::ops::Range;

use iced::Color;

/// What a stretch of code is, which picks its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tint {
    Keyword,
    String,
    Comment,
    /// Numbers and the language's own values (true, null).
    Literal,
    /// Attributes, decorators, preprocessor lines, variables in a shell.
    Meta,
    /// A diff's added and removed lines.
    Added,
    Removed,
}

impl Tint {
    /// Its colour in `theme`: GitHub's dark or light ones unless the theme
    /// chose others.
    pub fn color(self, theme: &crate::theme::Theme) -> Color {
        match self {
            Tint::Keyword => theme.code_keyword,
            Tint::String => theme.code_string,
            Tint::Comment => theme.code_comment,
            Tint::Literal => theme.code_literal,
            Tint::Meta => theme.code_meta,
            Tint::Added => theme.code_added,
            Tint::Removed => theme.code_removed,
        }
    }
}

/// The most code it colours; a longer block shows plain.
pub const MOST: usize = 32 * 1024;

/// Messages' Code block colours (on unless turned off): off, code shows
/// plain. Read as a block is laid out; the rows are laid out again when it
/// changes.
#[cfg(not(test))]
static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[cfg(test)]
thread_local! {
    /// A test's own switch, so one turning it off leaves the others'.
    static TEST_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

pub fn set_on(on: bool) {
    #[cfg(test)]
    TEST_ON.set(on);
    #[cfg(not(test))]
    ON.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn on() -> bool {
    #[cfg(test)]
    return TEST_ON.get();
    #[cfg(not(test))]
    ON.load(std::sync::atomic::Ordering::Relaxed)
}

/// How a language is scanned.
struct Grammar {
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    keywords: &'static [&'static str],
    literals: &'static [&'static str],
    /// Keywords in any case, as SQL's.
    any_case: bool,
    /// What starts a meta word: '#' a C preprocessor line, '@' a
    /// decorator, '$' a shell's variable.
    meta: Option<char>,
    /// '#' starts a preprocessor line, which is meta whole.
    preprocessor: bool,
}

const C_LITERALS: &[&str] = &[
    "true",
    "false",
    "null",
    "NULL",
    "nullptr",
    "None",
    "nil",
    "undefined",
    "this",
    "self",
    "Self",
    "super",
];

const RUST: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "static", "struct", "trait", "type", "unsafe", "use", "where", "while", "yield",
];
const JS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "of",
    "return",
    "static",
    "switch",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "interface",
    "type",
    "enum",
    "implements",
    "declare",
    "readonly",
    "as",
    "keyof",
    "public",
    "private",
    "protected",
];
const C: &[&str] = &[
    "auto",
    "break",
    "case",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "namespace",
    "new",
    "operator",
    "private",
    "protected",
    "public",
    "register",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "template",
    "throw",
    "try",
    "catch",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
    "bool",
    "constexpr",
    "override",
    "final",
];
const JAVA: &[&str] = &[
    "abstract",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "switch",
    "synchronized",
    "throw",
    "throws",
    "try",
    "void",
    "volatile",
    "while",
    "var",
    "val",
    "fun",
    "object",
    "when",
    "is",
    "in",
    "using",
    "namespace",
    "string",
    "bool",
    "async",
    "await",
    "override",
    "virtual",
    "readonly",
    "get",
    "set",
    "let",
    "func",
    "struct",
    "protocol",
    "extension",
    "guard",
    "init",
    "deinit",
    "where",
    "sealed",
    "data",
    "companion",
    "suspend",
];
const GO: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];
const PYTHON: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
    "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "match",
    "case",
];
const PY_LITERALS: &[&str] = &["True", "False", "None", "self", "cls"];
const SHELL: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "in", "function", "return", "local", "export", "echo", "exit", "set", "unset", "source", "cd",
    "sudo",
];
const RUBY: &[&str] = &[
    "def", "end", "if", "elsif", "else", "unless", "while", "do", "class", "module", "return",
    "require", "yield", "begin", "rescue", "then", "case", "when",
];
const SQL: &[&str] = &[
    "select",
    "from",
    "where",
    "insert",
    "into",
    "values",
    "update",
    "set",
    "delete",
    "create",
    "table",
    "drop",
    "alter",
    "add",
    "join",
    "left",
    "right",
    "inner",
    "outer",
    "on",
    "and",
    "or",
    "not",
    "null",
    "is",
    "in",
    "as",
    "order",
    "by",
    "group",
    "having",
    "limit",
    "offset",
    "distinct",
    "union",
    "all",
    "primary",
    "key",
    "foreign",
    "references",
    "index",
    "default",
    "case",
    "when",
    "then",
    "else",
    "end",
    "exists",
    "like",
    "between",
    "count",
    "begin",
    "commit",
    "rollback",
    "view",
    "with",
];
const LUA: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "for", "function", "goto", "if", "in", "local",
    "not", "or", "repeat", "return", "then", "until", "while",
];
const PHP: &[&str] = &[
    "abstract",
    "array",
    "as",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "echo",
    "else",
    "elseif",
    "extends",
    "final",
    "finally",
    "fn",
    "for",
    "foreach",
    "function",
    "global",
    "if",
    "implements",
    "include",
    "interface",
    "namespace",
    "new",
    "private",
    "protected",
    "public",
    "require",
    "return",
    "static",
    "switch",
    "throw",
    "trait",
    "try",
    "use",
    "var",
    "while",
];

const PLAIN: Grammar = Grammar {
    line_comments: &[],
    block_comment: None,
    quotes: "\"'",
    keywords: &[],
    literals: &[],
    any_case: false,
    meta: None,
    preprocessor: false,
};
const C_LIKE: Grammar = Grammar {
    line_comments: &["//"],
    block_comment: Some(("/*", "*/")),
    literals: C_LITERALS,
    ..PLAIN
};
const HASHED: Grammar = Grammar {
    line_comments: &["#"],
    ..PLAIN
};

/// What a block's fence names, scanned as which grammar; none for a
/// language it doesn't know.
fn grammar(language: &str) -> Option<Grammar> {
    Some(match language.to_ascii_lowercase().as_str() {
        "rs" | "rust" => Grammar {
            quotes: "\"",
            keywords: RUST,
            meta: Some('#'),
            ..C_LIKE
        },
        "js" | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "mjs" | "cjs" => Grammar {
            quotes: "\"'\x60",
            keywords: JS,
            meta: Some('@'),
            ..C_LIKE
        },
        "c" | "h" | "cpp" | "c++" | "cc" | "cxx" | "hpp" | "objc" | "glsl" | "hlsl" => Grammar {
            keywords: C,
            preprocessor: true,
            ..C_LIKE
        },
        "java" | "kotlin" | "kt" | "kts" | "cs" | "csharp" | "c#" | "swift" | "scala" | "dart"
        | "groovy" | "gradle" => Grammar {
            keywords: JAVA,
            meta: Some('@'),
            ..C_LIKE
        },
        "go" | "golang" => Grammar {
            quotes: "\"'\x60",
            keywords: GO,
            ..C_LIKE
        },
        "php" => Grammar {
            line_comments: &["//", "#"],
            keywords: PHP,
            meta: Some('$'),
            ..C_LIKE
        },
        "py" | "python" | "python3" | "gdscript" => Grammar {
            keywords: PYTHON,
            literals: PY_LITERALS,
            meta: Some('@'),
            ..HASHED
        },
        "sh" | "bash" | "shell" | "zsh" | "console" | "fish" | "ps1" | "powershell" | "ps" => {
            Grammar {
                keywords: SHELL,
                literals: &["true", "false"],
                meta: Some('$'),
                ..HASHED
            }
        }
        "rb" | "ruby" => Grammar {
            keywords: RUBY,
            literals: &["true", "false", "nil", "self"],
            meta: Some('@'),
            ..HASHED
        },
        "yaml" | "yml" | "toml" | "ini" | "cfg" | "conf" | "properties" | "dockerfile"
        | "makefile" | "cmake" | "nix" => Grammar {
            literals: &["true", "false", "null", "yes", "no", "on", "off"],
            ..HASHED
        },
        "sql" | "mysql" | "postgresql" | "postgres" | "sqlite" => Grammar {
            line_comments: &["--"],
            block_comment: Some(("/*", "*/")),
            keywords: SQL,
            literals: &["true", "false"],
            any_case: true,
            ..PLAIN
        },
        "lua" | "luau" => Grammar {
            line_comments: &["--"],
            block_comment: Some(("--[[", "]]")),
            keywords: LUA,
            literals: &["true", "false", "nil", "self"],
            ..PLAIN
        },
        "json" | "jsonc" | "json5" => Grammar {
            quotes: "\"",
            literals: &["true", "false", "null"],
            ..C_LIKE
        },
        "css" | "scss" | "less" => Grammar {
            block_comment: Some(("/*", "*/")),
            keywords: &["important"],
            meta: Some('@'),
            ..PLAIN
        },
        _ => return None,
    })
}

/// The code of a block in the language its fence names, as stretches
/// with their tint, in order and covering it all; one plain stretch for a
/// language it doesn't know, a block too long, or with code's colours off.
pub fn stretches(language: &str, code: &str) -> Vec<(Range<usize>, Option<Tint>)> {
    if code.len() > MOST {
        return vec![(0..code.len(), None)];
    }
    whole(language, code)
}

/// Whether it colours a language by this name.
#[cfg(test)]
pub fn knows(language: &str) -> bool {
    matches!(
        language,
        "diff" | "patch" | "html" | "xml" | "svg" | "xhtml" | "vue" | "svelte"
    ) || grammar(language).is_some()
}

/// [`stretches`] of code however long, for a view that keeps them rather
/// than reading the code again each time it's drawn (`file_view.rs`).
pub fn whole(language: &str, code: &str) -> Vec<(Range<usize>, Option<Tint>)> {
    let plain = || vec![(0..code.len(), None)];
    if !on() {
        return plain();
    }
    let language = language.trim();
    let marked = match language.to_ascii_lowercase().as_str() {
        "diff" | "patch" => diff(code),
        "html" | "xml" | "svg" | "xhtml" | "vue" | "svelte" => markup(code),
        _ => match grammar(language) {
            Some(grammar) => scan(&grammar, code),
            None => return plain(),
        },
    };
    joined(code.len(), marked)
}

/// The tinted stretches with the plain ones between them.
fn joined(length: usize, marked: Vec<(Range<usize>, Tint)>) -> Vec<(Range<usize>, Option<Tint>)> {
    let mut out = Vec::with_capacity(marked.len() * 2 + 1);
    let mut at = 0;
    for (range, tint) in marked {
        if range.start > at {
            out.push((at..range.start, None));
        }
        if range.end > range.start {
            out.push((range.clone(), Some(tint)));
        }
        at = range.end;
    }
    if at < length {
        out.push((at..length, None));
    }
    out
}

fn scan(grammar: &Grammar, code: &str) -> Vec<(Range<usize>, Tint)> {
    let bytes = code.as_bytes();
    let mut marked = Vec::new();
    let mut at = 0;
    let line_end = |at: usize| code[at..].find('\n').map_or(code.len(), |end| at + end);
    while at < bytes.len() {
        let rest = &code[at..];
        if let Some((open, close)) = grammar.block_comment
            && rest.starts_with(open)
        {
            let end = rest[open.len()..]
                .find(close)
                .map_or(code.len(), |end| at + open.len() + end + close.len());
            marked.push((at..end, Tint::Comment));
            at = end;
            continue;
        }
        if grammar
            .line_comments
            .iter()
            .any(|comment| rest.starts_with(comment))
        {
            let end = line_end(at);
            marked.push((at..end, Tint::Comment));
            at = end;
            continue;
        }
        let byte = bytes[at];
        if grammar.preprocessor && byte == b'#' {
            let end = line_end(at);
            marked.push((at..end, Tint::Meta));
            at = end;
            continue;
        }
        if grammar.quotes.as_bytes().contains(&byte) {
            let end = string_end(code, at);
            marked.push((at..end, Tint::String));
            at = end;
            continue;
        }
        if byte.is_ascii_digit() {
            let end = at
                + rest
                    .bytes()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_'))
                    .count();
            marked.push((at..end, Tint::Literal));
            at = end;
            continue;
        }
        if grammar
            .meta
            .is_some_and(|meta| meta as u32 == u32::from(byte))
        {
            // Rust's attribute, #[…] or #![…]: up to its closing bracket.
            if rest.starts_with("#[") || rest.starts_with("#![") {
                let end = attribute_end(code, at);
                marked.push((at..end, Tint::Meta));
                at = end;
                continue;
            }
            let end = at + 1 + word_length(&rest[1..]);
            if end > at + 1 {
                marked.push((at..end, Tint::Meta));
                at = end;
                continue;
            }
        }
        if byte.is_ascii_alphabetic() || byte == b'_' {
            let end = at + word_length(rest);
            let word = &code[at..end];
            let found = |list: &[&str]| {
                if grammar.any_case {
                    list.iter().any(|known| known.eq_ignore_ascii_case(word))
                } else {
                    list.contains(&word)
                }
            };
            if found(grammar.keywords) {
                marked.push((at..end, Tint::Keyword));
            } else if found(grammar.literals) {
                marked.push((at..end, Tint::Literal));
            }
            at = end;
            continue;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    marked
}

/// How far an attribute's closing bracket is looked for: a file of nothing
/// but `#[` lines would be read to its end for each.
const LONGEST_ATTRIBUTE: usize = 1024;

/// Where the attribute that starts at `at` in `code` ends: past the
/// bracket that closes its first, brackets in it and strings passed over;
/// its line's end when none does within [`LONGEST_ATTRIBUTE`].
fn attribute_end(code: &str, at: usize) -> usize {
    let bytes = code.as_bytes();
    let bytes = &bytes[..bytes.len().min(at + LONGEST_ATTRIBUTE)];
    let mut depth = 0_usize;
    let mut index = at;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => {
                index = string_end(code, index);
                continue;
            }
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return index + 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    code[at..].find('\n').map_or(code.len(), |end| at + end)
}

/// How long the word that starts the text is.
fn word_length(text: &str) -> usize {
    text.bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        .count()
}

/// Where the string opened by the quote at the byte at ends: past its
/// closing quote, a backslash escaping the next character, or at the
/// line's end for a quote other than a backtick left open.
fn string_end(code: &str, at: usize) -> usize {
    let quote = code.as_bytes()[at];
    let mut escaped = false;
    for (offset, byte) in code.as_bytes()[at + 1..].iter().enumerate() {
        let here = at + 1 + offset;
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'\n' if quote != b'\x60' => return here,
            _ if *byte == quote => return here + 1,
            _ => {}
        }
    }
    code.len()
}

/// A diff: added lines, removed ones, and the hunks' headers.
fn diff(code: &str) -> Vec<(Range<usize>, Tint)> {
    let mut marked = Vec::new();
    let mut at = 0;
    for line in code.split_inclusive('\n') {
        let end = at + line.trim_end_matches('\n').len();
        let tint = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
            Some(Tint::Meta)
        } else if line.starts_with('+') {
            Some(Tint::Added)
        } else if line.starts_with('-') {
            Some(Tint::Removed)
        } else {
            None
        };
        if let Some(tint) = tint {
            marked.push((at..end, tint));
        }
        at += line.len();
    }
    marked
}

/// HTML or XML: comments, tags' names, and their attributes' values.
fn markup(code: &str) -> Vec<(Range<usize>, Tint)> {
    let mut marked = Vec::new();
    let mut at = 0;
    while let Some(found) = code[at..].find('<') {
        let start = at + found;
        if code[start..].starts_with("<!--") {
            let end = code[start..]
                .find("-->")
                .map_or(code.len(), |end| start + end + 3);
            marked.push((start..end, Tint::Comment));
            at = end;
            continue;
        }
        let name = code[start + 1..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || b"/!?-:_".contains(byte))
            .count();
        let mut end = start + 1 + name;
        if name > 0 {
            marked.push((start..end, Tint::Keyword));
        }
        // The tag's attributes up to its close.
        while end < code.len() {
            let byte = code.as_bytes()[end];
            if byte == b'>' {
                end += 1;
                break;
            }
            if byte == b'"' || byte == b'\'' {
                let close = string_end(code, end);
                marked.push((end..close, Tint::String));
                end = close;
                continue;
            }
            end += code[end..].chars().next().map_or(1, char::len_utf8);
        }
        at = end.max(start + 1);
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tinted<'a>(language: &str, code: &'a str) -> Vec<(&'a str, Tint)> {
        stretches(language, code)
            .into_iter()
            .filter_map(|(range, tint)| Some((&code[range], tint?)))
            .collect()
    }

    #[test]
    fn rust_has_its_keywords_strings_comments_and_numbers() {
        let code = "fn main() { let s = \"hi \\\" there\"; // done\n 42 }";
        assert_eq!(
            tinted("rust", code),
            [
                ("fn", Tint::Keyword),
                ("let", Tint::Keyword),
                ("\"hi \\\" there\"", Tint::String),
                ("// done", Tint::Comment),
                ("42", Tint::Literal),
            ]
        );
        // An attribute, to its closing bracket, strings and brackets in it.
        let code_attr = "#[derive(Debug)]\n#![doc = \"a]\"]\n#[cfg(all(test, [x]))] fn";
        assert_eq!(
            tinted("rust", code_attr),
            [
                ("#[derive(Debug)]", Tint::Meta),
                ("#![doc = \"a]\"]", Tint::Meta),
                ("#[cfg(all(test, [x]))]", Tint::Meta),
                ("fn", Tint::Keyword),
            ]
        );
        // The stretches cover the code whole, in order.
        let whole: String = stretches("rs", code)
            .into_iter()
            .map(|(range, _)| &code[range])
            .collect();
        assert_eq!(whole, code);
    }

    #[test]
    fn python_sql_markup_and_a_diff_each_by_their_own_rules() {
        assert_eq!(
            tinted("py", "def f(): # x\n    return None"),
            [
                ("def", Tint::Keyword),
                ("# x", Tint::Comment),
                ("return", Tint::Keyword),
                ("None", Tint::Literal),
            ]
        );
        assert_eq!(
            tinted("sql", "SELECT a FROM t -- all"),
            [
                ("SELECT", Tint::Keyword),
                ("FROM", Tint::Keyword),
                ("-- all", Tint::Comment),
            ]
        );
        assert_eq!(
            tinted("diff", "@@ -1 +1 @@\n-old\n+new\n same"),
            [
                ("@@ -1 +1 @@", Tint::Meta),
                ("-old", Tint::Removed),
                ("+new", Tint::Added),
            ]
        );
        assert_eq!(
            tinted("html", "<a href=\"x\">hi</a>"),
            [
                ("<a", Tint::Keyword),
                ("\"x\"", Tint::String),
                ("</a", Tint::Keyword),
            ]
        );
        assert_eq!(
            tinted("cpp", "#include <x>\nint a;"),
            [("#include <x>", Tint::Meta), ("int", Tint::Keyword)]
        );
    }

    /// Somebody's file of attributes left open doesn't hold the window up:
    /// each is looked through so far, then ends with its line.
    #[test]
    fn an_attribute_left_open_ends_with_its_line() {
        let far = format!("#[\n{}] fn", " ".repeat(LONGEST_ATTRIBUTE));
        assert_eq!(
            tinted("rust", &far),
            [("#[", Tint::Meta), ("fn", Tint::Keyword)]
        );
        let open = "#[\n".repeat(1000);
        assert_eq!(tinted("rust", &open).len(), 1000);
    }

    #[test]
    fn an_unknown_language_or_a_long_block_shows_plain() {
        assert_eq!(stretches("klingon", "fn x"), [(0..4, None)]);
        assert_eq!(stretches("", "fn x"), [(0..4, None)]);
        let long = "a".repeat(MOST + 1);
        assert_eq!(stretches("rust", &long).len(), 1);
    }
}
