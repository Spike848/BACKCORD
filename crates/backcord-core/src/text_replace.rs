//! Text Replace, in Extra Features: rules that change what's written before
//! it goes, each a text to find and what to put in its place, or with
//! `regex` a regular expression whose replacement may name its groups
//! (`$1`, `${name}`). They run in their order on every message sent and
//! every edit saved, before anything else reads the text; a rule whose
//! expression doesn't compile is left out. The window keeps the rules in
//! `layout.json` and hands them here ([`set_rules`]); none turns it off.

use std::borrow::Cow;

/// A rule as `layout.json` keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rule {
    pub find: String,
    #[serde(default)]
    pub replace: String,
    /// `find` is a regular expression.
    #[serde(default)]
    pub regex: bool,
}

/// The most text an expression may compile to, so a rule can't hold the
/// window up: regex's own unit, about a megabyte.
const SIZE_LIMIT: usize = 1 << 20;

/// A rule ready to run.
enum Compiled {
    Plain(String, String),
    Pattern(regex::Regex, String),
}

impl Compiled {
    fn of(rule: &Rule) -> Result<Option<Self>, String> {
        if rule.find.is_empty() {
            return Ok(None);
        }
        if !rule.regex {
            return Ok(Some(Self::Plain(rule.find.clone(), rule.replace.clone())));
        }
        regex::RegexBuilder::new(&rule.find)
            .size_limit(SIZE_LIMIT)
            .build()
            .map(|pattern| Some(Self::Pattern(pattern, rule.replace.clone())))
            .map_err(|error| error.to_string())
    }

    fn run<'a>(&self, text: Cow<'a, str>) -> Cow<'a, str> {
        match self {
            Self::Plain(find, replace) if text.contains(find.as_str()) => {
                Cow::Owned(text.replace(find.as_str(), replace))
            }
            Self::Plain(..) => text,
            Self::Pattern(pattern, replace) => match pattern.replace_all(&text, replace.as_str()) {
                Cow::Borrowed(_) => text,
                Cow::Owned(changed) => Cow::Owned(changed),
            },
        }
    }
}

#[cfg(not(test))]
static RULES: std::sync::RwLock<Vec<Compiled>> = std::sync::RwLock::new(Vec::new());

#[cfg(any(test, feature = "test-fixtures"))]
thread_local! {
    /// A test's own rules, once it sets them: the tests, side by side,
    /// don't run each other's. Its other threads read the program's, as
    /// a [`crate::shared::Shared`]'s; this crate's own tests, none.
    static TEST_RULES: std::cell::RefCell<Option<Vec<Compiled>>> = const { std::cell::RefCell::new(None) };
}

/// Sets the rules that run on what's sent: none turns Text Replace off.
pub fn set_rules(rules: &[Rule]) {
    let compile = || -> Vec<Compiled> {
        rules
            .iter()
            .filter_map(|rule| Compiled::of(rule).ok().flatten())
            .collect()
    };
    #[cfg(any(test, feature = "test-fixtures"))]
    let _ = TEST_RULES.try_with(|rules| *rules.borrow_mut() = Some(compile()));
    #[cfg(not(test))]
    {
        *RULES
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = compile();
    }
}

/// `text` with the rules set run over it, in their order; as it was when
/// none changes it.
pub fn apply(text: &str) -> Cow<'_, str> {
    let run = |rules: &[Compiled]| {
        rules
            .iter()
            .fold(Cow::Borrowed(text), |text, rule| rule.run(text))
    };
    #[cfg(any(test, feature = "test-fixtures"))]
    if let Ok(Some(changed)) = TEST_RULES.try_with(|rules| {
        rules.borrow().as_deref().map(|rules| match run(rules) {
            Cow::Borrowed(_) => Cow::Borrowed(text),
            Cow::Owned(changed) => Cow::Owned(changed),
        })
    }) {
        return changed;
    }
    #[cfg(test)]
    return Cow::Borrowed(text);
    #[cfg(not(test))]
    run(&RULES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// What `rules` make of `text`, for the settings' test field; or why a
/// rule can't run, by its place, from 0.
pub fn try_rules(rules: &[Rule], text: &str) -> Result<String, (usize, String)> {
    let mut changed = Cow::Borrowed(text);
    for (at, rule) in rules.iter().enumerate() {
        match Compiled::of(rule) {
            Ok(Some(compiled)) => changed = compiled.run(changed),
            Ok(None) => {}
            Err(why) => return Err((at, why)),
        }
    }
    Ok(changed.into_owned())
}

/// Why a rule can't run, if it can't: its expression doesn't compile.
pub fn problem(rule: &Rule) -> Option<String> {
    Compiled::of(rule).err()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(find: &str, replace: &str, regex: bool) -> Rule {
        Rule {
            find: find.into(),
            replace: replace.into(),
            regex,
        }
    }

    #[test]
    fn rules_run_in_order_plain_or_as_expressions() {
        let rules = [
            rule("teh", "the", false),
            rule(r"(\d+)x", "$1 times", true),
            rule("", "never", false),
        ];
        assert_eq!(
            try_rules(&rules, "teh cat ran 3x, teh end").as_deref(),
            Ok("the cat ran 3 times, the end")
        );
        assert_eq!(
            try_rules(&[rule("(", "x", true)], "a(b").map_err(|(at, _)| at),
            Err(0),
            "an expression that doesn't compile says so"
        );
        assert!(problem(&rule("(", "", true)).is_some());
        assert!(
            problem(&rule("(", "", false)).is_none(),
            "plain text is any text"
        );
    }

    #[test]
    fn set_rules_change_what_apply_gives_and_none_leave_it() {
        assert!(matches!(apply("hello"), Cow::Borrowed("hello")));
        set_rules(&[rule("hello", "hi", false), rule("[", "", true)]);
        assert_eq!(
            apply("hello there"),
            "hi there",
            "a broken rule is left out"
        );
        assert!(matches!(apply("nothing"), Cow::Borrowed(_)));
        set_rules(&[]);
        assert_eq!(apply("hello"), "hello");
    }
}
