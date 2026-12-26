//! Auto Code Block (`settings/pages/compose_extras_page.rs`): whether text pasted
//! in the composer is code, and in which language, by what its lines look
//! like. Code is wrapped in a block that names the language, which colours
//! it; what reads as prose is left alone.

/// A language's name as a code block's fence takes it, and what its code
/// says: each is looked for in the text, and the language that finds most
/// is the one.
const SIGNS: [(&str, &[&str]); 16] = [
    (
        "rs",
        &[
            "fn ",
            "let mut ",
            "impl ",
            "pub fn ",
            "pub struct ",
            "use std::",
            "::new(",
            "-> ",
            "println!(",
            "#[derive(",
            "match ",
            "&mut ",
            "Some(",
            "=> ",
            "&self",
        ],
    ),
    (
        "py",
        &[
            "def ",
            "import ",
            "from ",
            "elif ",
            "print(",
            "self.",
            "None",
            "True",
            "False",
            "__init__",
            "except ",
            "lambda ",
            "    return ",
            "if __name__",
        ],
    ),
    (
        "js",
        &[
            "const ",
            "let ",
            "function ",
            "=> {",
            "console.log(",
            "require(",
            "export ",
            "document.",
            "await ",
            "===",
            "!==",
            "var ",
            "async ",
            "new Promise",
            "undefined",
        ],
    ),
    (
        "ts",
        &[
            ": string",
            ": number",
            ": boolean",
            "interface ",
            "type ",
            "as const",
            "readonly ",
            ": Promise<",
            "export type ",
            "implements ",
            "enum ",
            "?: ",
        ],
    ),
    (
        "cpp",
        &[
            "#include <",
            "std::",
            "cout <<",
            "int main(",
            "nullptr",
            "template <",
            "template<",
            "namespace ",
            "->",
            "::",
            "public:",
            "private:",
            "vector<",
        ],
    ),
    (
        "c",
        &[
            "#include <",
            "int main(",
            "printf(",
            "malloc(",
            "sizeof(",
            "struct ",
            "#define ",
            "void ",
            "char *",
            "NULL",
            "return 0;",
        ],
    ),
    (
        "cs",
        &[
            "using System",
            "namespace ",
            "public class ",
            "Console.WriteLine(",
            "static void Main",
            "private ",
            "public ",
            "string[] ",
            "var ",
            "new List<",
            "get; set;",
        ],
    ),
    (
        "java",
        &[
            "public class ",
            "System.out.println(",
            "import java.",
            "public static void main",
            "private ",
            "@Override",
            "new ArrayList<",
            "extends ",
            "implements ",
            "String[] ",
        ],
    ),
    (
        "go",
        &[
            "package ",
            "func ",
            ":= ",
            "fmt.",
            "import (",
            "err != nil",
            "go func",
            "chan ",
            "defer ",
            "interface{}",
        ],
    ),
    (
        "sh",
        &[
            "#!/bin/",
            "#!/usr/bin/env ",
            "echo ",
            "sudo ",
            "fi\n",
            "done\n",
            "then\n",
            "export ",
            "apt ",
            "cd ",
            "grep ",
            " | ",
            "$(",
            "chmod ",
            "curl ",
        ],
    ),
    (
        "sql",
        &[
            "select ",
            " from ",
            " where ",
            "insert into ",
            "create table ",
            "update ",
            " join ",
            "group by ",
            "order by ",
            "delete from ",
            "values (",
        ],
    ),
    (
        "html",
        &[
            "<!doctype",
            "<html",
            "</div>",
            "<div",
            "</span>",
            "<body",
            "<head",
            "</p>",
            "<a href=",
            "<script",
            "</",
        ],
    ),
    (
        "css",
        &[
            "{\n",
            "color:",
            "margin:",
            "padding:",
            "display:",
            "font-",
            "px;",
            "background",
            "@media ",
            "border",
            ": flex",
        ],
    ),
    (
        "lua",
        &[
            "local ",
            "function ",
            "end\n",
            " then\n",
            "nil",
            "~=",
            "..",
            "elseif ",
            "pairs(",
            "require(",
        ],
    ),
    (
        "php",
        &[
            "<?php",
            "$this->",
            "echo ",
            "function ",
            "=> ",
            "->",
            "array(",
            "public function ",
            "namespace ",
            "use ",
        ],
    ),
    (
        "toml",
        &[
            "[package]",
            "[dependencies]",
            " = \"",
            " = true",
            " = false",
            "[[",
            "version = ",
        ],
    ),
];

/// The least signs a language has to show, and the least lines of code.
const LEAST: usize = 3;
const LINES: usize = 2;

/// The language `pasted` is written in, as a fence names it: empty for
/// code in none this knows, and none at all for what isn't code.
pub fn language(pasted: &str) -> Option<&'static str> {
    let text = pasted.trim();
    if text.contains("```") {
        return None;
    }
    // Its lines with something on them, read once for the tests below.
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.len() < LINES {
        return None;
    }
    // What says its own name first.
    if (text.starts_with('{') || text.starts_with('['))
        && serde_json::from_str::<serde_json::Value>(text).is_ok()
    {
        return Some("json");
    }
    if text.starts_with("diff --git ")
        || text.starts_with("--- ") && text.contains("\n+++ ") && text.contains("\n@@ ")
    {
        return Some("diff");
    }
    if text.starts_with("<?xml") {
        return Some("xml");
    }
    // SQL and HTML are written in either case, and SQL across lines.
    let lowered = format!(" {} ", text.to_ascii_lowercase().replace('\n', " \n "));
    let cased = format!("{text}\n");
    let count = |name: &str, signs: &[&str]| {
        let within = if matches!(name, "sql" | "html") {
            &lowered
        } else {
            &cased
        };
        signs.iter().filter(|sign| within.contains(**sign)).count()
    };
    let mut best: Option<(&'static str, usize)> = None;
    let mut typed = 0;
    for (name, signs) in SIGNS {
        let found = count(name, signs);
        if name == "ts" {
            // TypeScript is JavaScript with types: its signs add to it.
            typed = found;
            continue;
        }
        if found >= LEAST && best.is_none_or(|(_, most)| found > most) {
            best = Some((name, found));
        }
    }
    // Words alone aren't code: half its lines have code's marks too.
    if let Some((name, _)) = best
        && marked(&lines)
    {
        return Some(if name == "js" && typed >= 2 {
            "ts"
        } else {
            name
        });
    }
    looks_like_code(&lines).then_some("")
}

/// Whether at least half the `lines` (those with something on them) have
/// a mark prose seldom has, or are set in.
fn marked(lines: &[&str]) -> bool {
    let marked = lines
        .iter()
        .filter(|line| {
            line.starts_with("    ")
                || line.starts_with('\t')
                || line.contains([
                    '{', '}', '(', ')', ';', '=', '<', '>', '[', ']', '#', '\u{24}', '|',
                ])
        })
        .count();
    marked * 2 >= lines.len()
}

/// Whether most of the `lines` (those with something on them, at least
/// [`LINES`]) end as code's do or are set in, as prose's aren't.
fn looks_like_code(lines: &[&str]) -> bool {
    let coded = lines
        .iter()
        .filter(|line| {
            let end = line.trim_end();
            end.ends_with([';', '{', '}', ')', ',', ':'])
                && (end.ends_with([';', '{', '}'])
                    || line.starts_with("    ")
                    || line.starts_with('\t'))
        })
        .count();
    coded * 3 >= lines.len() * 2
}

/// `pasted` in a code block, if it's code: with its language's name, its
/// outer blank lines gone.
pub fn wrapped(pasted: &str) -> Option<String> {
    let language = language(pasted)?;
    let code = pasted.trim_matches(['\n', '\r']).trim_end();
    Some(format!("```{language}\n{code}\n```"))
}

/// Whether the caret, after `before`, is in a code block left open: what's
/// pasted there is code already.
pub fn in_block(before: &str) -> bool {
    before.matches("```").count() % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_language_of_what_is_pasted() {
        let rust =
            "pub fn add(a: u32, b: u32) -> u32 {\n    let mut sum = a;\n    sum += b;\n    sum\n}";
        assert_eq!(language(rust), Some("rs"));
        let python = "import os\n\ndef main():\n    print(os.getcwd())\n    return None\n";
        assert_eq!(language(python), Some("py"));
        let javascript =
            "const fs = require('fs');\nfunction read(path) {\n  console.log(path);\n}\n";
        assert_eq!(language(javascript), Some("js"));
        let json = "{\n  \"name\": \"x\",\n  \"list\": [1, 2]\n}";
        assert_eq!(language(json), Some("json"));
        let sql = "SELECT name, age\nFROM people\nWHERE age > 30\nORDER BY name;";
        assert_eq!(language(sql), Some("sql"));
        let shell = "#!/bin/bash\ncd /tmp\necho hello | grep h\n";
        assert_eq!(language(shell), Some("sh"));
        let diff = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b";
        assert_eq!(language(diff), Some("diff"));
        let c = "#include <stdio.h>\nint main(void) {\n    printf(\"hi\");\n    return 0;\n}";
        assert_eq!(language(c), Some("c"));
    }

    #[test]
    fn leaves_prose_and_single_lines_alone() {
        assert_eq!(language("let me know when you're free"), None, "one line");
        assert_eq!(
            language("Hi all,\nthe meeting moved to Friday.\nSee you there!"),
            None
        );
        assert_eq!(language("first\nsecond\nthird"), None);
        assert_eq!(
            language(
                "Please select the file,\nupdate it from the list\nand send it where it goes."
            ),
            None,
            "words code uses too"
        );
        let typed = "interface Point {\n  x: number;\n}\nconst origin: Point = { x: 0 };\nexport function f(p: Point): number {\n  return p.x;\n}";
        assert_eq!(language(typed), Some("ts"));
        assert_eq!(language("```rs\nfn x() {}\n```"), None, "a block already");
        assert_eq!(wrapped("just\nwords here"), None);
    }

    #[test]
    fn code_in_no_known_language_gets_a_plain_block() {
        let odd = "set x 1;\nset y 2;\nputs [expr {$x + $y}];";
        assert_eq!(language(odd), Some(""));
        assert_eq!(wrapped(odd).unwrap(), format!("```\n{odd}\n```"));
        let rust = "\nfn main() {\n    let mut a = Some(1);\n}\n\n";
        assert_eq!(
            wrapped(rust).unwrap(),
            "```rs\nfn main() {\n    let mut a = Some(1);\n}\n```"
        );
    }

    #[test]
    fn knows_a_block_left_open() {
        assert!(in_block("see ```py\nprint(1)"));
        assert!(!in_block("see ```py\nprint(1)\n``` and "));
        assert!(!in_block(""));
    }
}
