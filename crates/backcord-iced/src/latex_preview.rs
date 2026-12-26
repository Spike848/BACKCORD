//! LaTeX Preview (`settings/pages/compose_extras_page.rs`): the formulas a message
//! writes between `$$` and `$$`, or in a ```latex block, drawn under it as
//! equations. A small reader of its own for what people write most:
//! fractions, roots, powers and indices, Greek letters, the common
//! operators and arrows, `\text` and its kin. What it doesn't know shows
//! as written.

use backcord_core::chat::ChatMessage;
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{Space, column, container, row, text},
};

use crate::{
    app::Message,
    settings::compose_extras_page::{ComposeExtras, is_on},
};

/// The most formulas of a message drawn, and the longest one read.
const FORMULAS: usize = 4;
const LONGEST: usize = 800;
/// A formula's letters' size, and the least a part of it shrinks to.
const SIZE: f32 = 18.0;
const LEAST: f32 = 10.0;

/// A part of a formula.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String),
    /// Parts one after another.
    Group(Vec<Node>),
    /// One over another.
    Frac(Vec<Node>, Vec<Node>),
    /// Under a root's bar, with its index if it has one.
    Sqrt(Option<Vec<Node>>, Vec<Node>),
    /// A part with what's raised after it, what's lowered, or both.
    Script(Box<Node>, Option<Vec<Node>>, Option<Vec<Node>>),
    /// `\\`: what follows goes on a new line.
    Break,
}

/// The formulas `body` writes: between `$$` and `$$` outside code, and
/// in its ```latex and ```tex blocks.
pub fn formulas(body: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = body;
    loop {
        let (plain, block, after) = match rest.find("```") {
            Some(start) => {
                let inside = &rest[start + 3..];
                match inside.find("```") {
                    Some(end) => (&rest[..start], Some(&inside[..end]), &inside[end + 3..]),
                    None => (rest, None, ""),
                }
            }
            None => (rest, None, ""),
        };
        let mut text = plain;
        while let Some(start) = text.find("$$") {
            let inside = &text[start + 2..];
            let Some(end) = inside.find("$$") else {
                break;
            };
            let formula = inside[..end].trim();
            if !formula.is_empty() {
                found.push(formula);
            }
            text = &inside[end + 2..];
        }
        if let Some(block) = block {
            let (language, code) = block.split_once('\n').unwrap_or(("", block));
            let language = language.trim();
            if (language.eq_ignore_ascii_case("latex") || language.eq_ignore_ascii_case("tex"))
                && !code.trim().is_empty()
            {
                found.push(code.trim());
            }
        }
        if after.is_empty() {
            break;
        }
        rest = after;
    }
    found.retain(|formula| formula.len() <= LONGEST);
    found.truncate(FORMULAS);
    found
}

/// A command's sign: Greek letters, operators, relations, arrows.
fn sign(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "times" => "×",
        "div" => "÷",
        "cdot" => "·",
        "pm" => "±",
        "mp" => "∓",
        "ast" => "∗",
        "star" => "⋆",
        "circ" => "∘",
        "bullet" => "∙",
        "oplus" => "⊕",
        "otimes" => "⊗",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "ne" | "neq" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "∼",
        "simeq" => "≃",
        "cong" => "≅",
        "propto" => "∝",
        "ll" => "≪",
        "gg" => "≫",
        "in" => "∈",
        "notin" => "∉",
        "ni" => "∋",
        "subset" => "⊂",
        "supset" => "⊃",
        "subseteq" => "⊆",
        "supseteq" => "⊇",
        "cup" => "∪",
        "cap" => "∩",
        "setminus" => "∖",
        "emptyset" | "varnothing" => "∅",
        "forall" => "∀",
        "exists" => "∃",
        "nexists" => "∄",
        "neg" | "lnot" => "¬",
        "land" | "wedge" => "∧",
        "lor" | "vee" => "∨",
        "therefore" => "∴",
        "because" => "∵",
        "to" | "rightarrow" => "→",
        "leftarrow" | "gets" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" | "implies" => "⇒",
        "Leftarrow" => "⇐",
        "Leftrightarrow" | "iff" => "⇔",
        "mapsto" => "↦",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "sum" => "∑",
        "prod" => "∏",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "partial" => "∂",
        "nabla" => "∇",
        "infty" => "∞",
        "angle" => "∠",
        "perp" => "⊥",
        "parallel" => "∥",
        "triangle" => "△",
        "degree" => "°",
        "prime" => "′",
        "hbar" => "ℏ",
        "ell" => "ℓ",
        "Re" => "ℜ",
        "Im" => "ℑ",
        "aleph" => "ℵ",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "lbrace" => "{",
        "rbrace" => "}",
        "vert" | "mid" => "|",
        "Vert" | "|" => "‖",
        "backslash" => "\\",
        "quad" => "  ",
        "qquad" => "    ",
        // The functions written upright, as they are.
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "cot" => "cot",
        "sec" => "sec",
        "csc" => "csc",
        "arcsin" => "arcsin",
        "arccos" => "arccos",
        "arctan" => "arctan",
        "sinh" => "sinh",
        "cosh" => "cosh",
        "tanh" => "tanh",
        "log" => "log",
        "ln" => "ln",
        "lg" => "lg",
        "exp" => "exp",
        "lim" => "lim",
        "max" => "max",
        "min" => "min",
        "sup" => "sup",
        "inf" => "inf",
        "det" => "det",
        "dim" => "dim",
        "gcd" => "gcd",
        "ker" => "ker",
        "deg" => "deg",
        "arg" => "arg",
        "mod" => "mod",
        "bmod" => " mod ",
        _ => return None,
    })
}

/// `\mathbb`'s letters.
fn double_struck(letter: char) -> Option<char> {
    Some(match letter {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        _ => return None,
    })
}

/// The reader: where it is in the formula's letters.
struct Reader<'a> {
    letters: std::iter::Peekable<std::str::Chars<'a>>,
    /// How deep in braces, so one written wrong can't go deep for ever.
    depth: usize,
}

/// A formula's parts.
pub fn parse(formula: &str) -> Vec<Node> {
    let mut reader = Reader {
        letters: formula.chars().peekable(),
        depth: 0,
    };
    let mut nodes = Vec::new();
    // A stray closing brace ends a group that never began: read on.
    loop {
        nodes.extend(reader.sequence());
        if reader.letters.next().is_none() {
            break;
        }
    }
    nodes
}

impl Reader<'_> {
    /// Parts up to a closing brace, which stays, or the end.
    fn sequence(&mut self) -> Vec<Node> {
        let mut nodes: Vec<Node> = Vec::new();
        while let Some(&letter) = self.letters.peek() {
            if letter == '}' {
                break;
            }
            if letter == '^' || letter == '_' {
                self.letters.next();
                let script = self.argument();
                let base = nodes.pop().unwrap_or(Node::Text(String::new()));
                let (base, mut raised, mut lowered) = match base {
                    Node::Script(base, raised, lowered) => (base, raised, lowered),
                    other => (Box::new(other), None, None),
                };
                if letter == '^' {
                    raised = Some(script);
                } else {
                    lowered = Some(script);
                }
                nodes.push(Node::Script(base, raised, lowered));
                continue;
            }
            if let Some(node) = self.part() {
                match (nodes.last_mut(), node) {
                    (Some(Node::Text(before)), Node::Text(more)) => before.push_str(&more),
                    (_, node) => nodes.push(node),
                }
            }
        }
        nodes
    }

    /// What a command takes: a group in braces, or the next part alone.
    fn argument(&mut self) -> Vec<Node> {
        while self.letters.peek() == Some(&' ') {
            self.letters.next();
        }
        if self.letters.peek() == Some(&'{') {
            self.letters.next();
            return self.group();
        }
        self.part().into_iter().collect()
    }

    /// A group's parts, its opening brace read already.
    fn group(&mut self) -> Vec<Node> {
        if self.depth >= 24 {
            return Vec::new();
        }
        self.depth += 1;
        let nodes = self.sequence();
        self.depth -= 1;
        if self.letters.peek() == Some(&'}') {
            self.letters.next();
        }
        nodes
    }

    /// A group's letters as written, for `\text` and environments' names.
    fn raw(&mut self) -> String {
        while self.letters.peek() == Some(&' ') {
            self.letters.next();
        }
        if self.letters.peek() != Some(&'{') {
            return self.letters.next().map(String::from).unwrap_or_default();
        }
        self.letters.next();
        let mut written = String::new();
        let mut depth = 0;
        for letter in self.letters.by_ref() {
            match letter {
                '{' => depth += 1,
                '}' if depth == 0 => break,
                '}' => depth -= 1,
                _ => {}
            }
            written.push(letter);
        }
        written
    }

    /// The next part; none for what draws nothing.
    fn part(&mut self) -> Option<Node> {
        let letter = self.letters.next()?;
        match letter {
            '{' => Some(Node::Group(self.group())),
            '\\' => self.command(),
            '&' => Some(Node::Text("  ".into())),
            '\n' | '\r' | '\t' | ' ' => None,
            '~' => Some(Node::Text(" ".into())),
            '-' => Some(Node::Text("−".into())),
            '\'' => Some(Node::Text("′".into())),
            '=' | '+' | '<' | '>' => Some(Node::Text(format!(" {letter} "))),
            other => Some(Node::Text(other.into())),
        }
    }

    fn command(&mut self) -> Option<Node> {
        let mut name = String::new();
        while let Some(&letter) = self.letters.peek() {
            if !letter.is_ascii_alphabetic() {
                break;
            }
            name.push(letter);
            self.letters.next();
        }
        if name.is_empty() {
            // A sign after the backslash: a line break, a space, or itself.
            return match self.letters.next()? {
                '\\' => Some(Node::Break),
                ',' | ';' | ':' | ' ' | '!' => Some(Node::Text(" ".into())),
                '|' => Some(Node::Text("‖".into())),
                other => Some(Node::Text(other.into())),
            };
        }
        match name.as_str() {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let over = self.argument();
                Some(Node::Frac(over, self.argument()))
            }
            "binom" => {
                let over = self.argument();
                let under = self.argument();
                Some(Node::Group(vec![
                    Node::Text("(".into()),
                    Node::Frac(over, under),
                    Node::Text(")".into()),
                ]))
            }
            "sqrt" => {
                let mut index = None;
                if self.letters.peek() == Some(&'[') {
                    self.letters.next();
                    let mut written = String::new();
                    for letter in self.letters.by_ref() {
                        if letter == ']' {
                            break;
                        }
                        written.push(letter);
                    }
                    index = Some(parse(&written));
                }
                Some(Node::Sqrt(index, self.argument()))
            }
            "text" | "textrm" | "textbf" | "textit" | "mathrm" | "mathbf" | "mathit" | "mathsf"
            | "mathtt" | "mathcal" | "operatorname" | "boldsymbol" | "bm" => {
                Some(Node::Text(self.raw()))
            }
            "mathbb" => {
                let written = self.raw();
                Some(Node::Text(
                    written
                        .chars()
                        .map(|letter| double_struck(letter).unwrap_or(letter))
                        .collect(),
                ))
            }
            "overline" | "bar" | "vec" | "hat" | "tilde" | "dot" | "underline" => {
                // The mark over it, as Unicode joins one to a letter.
                let mark = match name.as_str() {
                    "vec" => '\u{20d7}',
                    "hat" => '\u{302}',
                    "tilde" => '\u{303}',
                    "dot" => '\u{307}',
                    "underline" => '\u{332}',
                    _ => '\u{305}',
                };
                let mut inner = self.argument();
                match inner.as_mut_slice() {
                    [Node::Text(words)] => {
                        let marked: String =
                            words.chars().flat_map(|letter| [letter, mark]).collect();
                        Some(Node::Text(marked))
                    }
                    _ => Some(Node::Group(inner)),
                }
            }
            // What only sizes or places what follows.
            "left" | "right" | "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl"
            | "Bigr" | "middle" => {
                if self.letters.peek() == Some(&'.') {
                    self.letters.next();
                }
                None
            }
            "displaystyle" | "textstyle" | "scriptstyle" | "limits" | "nolimits" | "nonumber"
            | "hline" => None,
            "begin" | "end" => {
                self.raw();
                (name == "end").then_some(Node::Break)
            }
            _ => Some(Node::Text(match sign(&name) {
                Some(sign) => sign.to_owned(),
                None => format!("\\{name}"),
            })),
        }
    }
}

/// The formula's lines: its parts cut at each line break.
fn lines(nodes: Vec<Node>) -> Vec<Vec<Node>> {
    let mut lines = vec![Vec::new()];
    for node in nodes {
        if node == Node::Break {
            lines.push(Vec::new());
        } else if let Some(line) = lines.last_mut() {
            line.push(node);
        }
    }
    lines.retain(|line| !line.is_empty());
    lines
}

/// Parts one after another, on one line.
fn sequence<'a>(nodes: &[Node], size: f32, ink: Color) -> Element<'a, Message> {
    let mut line = row![].align_y(Alignment::Center);
    for node in nodes {
        line = line.push(draw(node, size, ink));
    }
    line.into()
}

/// A line as wide as what it's in a column with.
fn bar<'a>(ink: Color) -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fill)
        .height(1)
        .style(move |_| iced::widget::container::Style {
            background: Some(ink.into()),
            ..Default::default()
        })
        .into()
}

fn draw<'a>(node: &Node, size: f32, ink: Color) -> Element<'a, Message> {
    let smaller = (size * 0.72).max(LEAST);
    match node {
        Node::Text(words) => text(words.clone()).size(size).color(ink).into(),
        Node::Group(nodes) => sequence(nodes, size, ink),
        Node::Break => Space::new().into(),
        Node::Frac(over, under) => {
            let size = (size * 0.86).max(LEAST);
            // The column takes its parts' width, and the bar all of it.
            container(
                column![
                    container(sequence(over, size, ink)).padding([0, 3]),
                    bar(ink),
                    container(sequence(under, size, ink)).padding([0, 3]),
                ]
                .spacing(1)
                .align_x(Alignment::Center)
                .width(Length::Shrink),
            )
            .padding([0, 2])
            .into()
        }
        Node::Sqrt(index, inner) => {
            let mut root = row![].align_y(Alignment::Center);
            if let Some(index) = index {
                root = root.push(
                    container(sequence(index, smaller, ink))
                        .padding(Padding::ZERO.bottom(size * 0.5)),
                );
            }
            root.push(text("√").size(size * 1.15).color(ink))
                .push(
                    column![
                        bar(ink),
                        container(sequence(inner, size, ink)).padding([0, 2])
                    ]
                    .spacing(1)
                    .width(Length::Shrink),
                )
                .into()
        }
        Node::Script(base, raised, lowered) => {
            let half = size * 0.55;
            let part = |nodes: &Option<Vec<Node>>| -> Element<'a, Message> {
                match nodes {
                    Some(nodes) => sequence(nodes, smaller, ink),
                    None => Space::new().height(half).into(),
                }
            };
            row![
                draw(base, size, ink),
                column![part(raised), part(lowered)].width(Length::Shrink)
            ]
            .align_y(Alignment::Center)
            .into()
        }
    }
}

/// The equations under `message`, while LaTeX Preview is on.
pub fn under<'a>(ctx: crate::ctx::Ctx<'a>, message: &'a ChatMessage) -> Vec<Element<'a, Message>> {
    if !is_on(&ctx.layout.prefs, ComposeExtras::MathPreview)
        || !(message.body.contains("$$") || message.body.contains("```"))
    {
        return Vec::new();
    }
    let theme = ctx.look.theme;
    let (ink, ground) = (theme.text, theme.sunken);
    formulas(&message.body)
        .into_iter()
        .filter_map(|formula| {
            let lines = lines(parse(formula));
            if lines.is_empty() {
                return None;
            }
            let mut drawn = column![].spacing(6);
            for line in &lines {
                drawn = drawn.push(sequence(line, SIZE, ink));
            }
            Some(
                container(
                    container(drawn)
                        .clip(true)
                        .padding(Padding::from([8, 12]))
                        .style(move |_| crate::style::rounded(ground, 6)),
                )
                .padding(Padding::ZERO.top(4))
                .into(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(words: &str) -> Node {
        Node::Text(words.into())
    }

    #[test]
    fn finds_formulas_between_dollars_and_in_latex_blocks_not_in_code() {
        let body = "so $$ x^2 $$ and $$\\frac{1}{2}$$\n```rs\nlet a = \"$$ no $$\";\n```\n```latex\nE = mc^2\n``` $$ open";
        assert_eq!(formulas(body), ["x^2", "\\frac{1}{2}", "E = mc^2"]);
        assert!(formulas("costs $5 and $$").is_empty());
        assert!(formulas("$$$$").is_empty());
        let many = "$$a$$ ".repeat(9);
        assert_eq!(formulas(&many).len(), FORMULAS);
    }

    #[test]
    fn reads_fractions_roots_scripts_and_signs() {
        assert_eq!(
            parse("\\frac{a}{b}"),
            [Node::Frac(vec![said("a")], vec![said("b")])]
        );
        assert_eq!(
            parse("x_i^2"),
            [Node::Script(
                Box::new(said("x")),
                Some(vec![said("2")]),
                Some(vec![said("i")])
            )]
        );
        assert_eq!(
            parse("\\sqrt[3]{x}"),
            [Node::Sqrt(Some(vec![said("3")]), vec![said("x")])]
        );
        assert_eq!(parse("\\alpha \\le \\beta"), [said("α≤β")]);
        assert_eq!(parse("\\mathbb{R}\\text{ if }n"), [said("ℝ if n")]);
        assert_eq!(parse("a \\\\ b"), [said("a"), Node::Break, said("b")]);
        assert_eq!(parse("\\unknown"), [said("\\unknown")]);
        assert_eq!(parse("\\left( x \\right)"), [said("(x)")]);
    }

    #[test]
    fn what_is_written_wrong_still_ends() {
        assert_eq!(parse("}}a"), [said("a")]);
        assert_eq!(parse("\\frac{1"), [Node::Frac(vec![said("1")], vec![])]);
        assert_eq!(
            parse("^"),
            [Node::Script(Box::new(said("")), Some(vec![]), None)]
        );
        let deep = "{".repeat(200);
        let _ = parse(&deep);
        let _ = parse("\\");
        assert_eq!(lines(parse("a \\\\ \\\\ b")).len(), 2);
    }
}
