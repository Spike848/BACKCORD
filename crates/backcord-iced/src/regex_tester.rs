//! Regex Tester (settings/pages/inspect_tools_page.rs): under a regex code
//! block, a field to try its pattern on a text, and what it found. The
//! pattern runs off the window's thread (backcord_core::regex_tester); one
//! pattern is tried at a time, the last typed for.

use std::cell::RefCell;

use backcord_core::regex_tester::{self as core, Found};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Task,
    widget::{column, text, text_input},
};

use crate::app::Message;
use crate::inspect_tools::Event;

/// What a try gives.
pub type Tested = Result<(Vec<Found>, usize), String>;

/// What's being tried: the block, the text typed for it and what came of
/// it.
#[derive(Default)]
struct Tried {
    on: bool,
    block: String,
    typed: String,
    said: String,
}

thread_local! {
    static TRIED: RefCell<Tried> = RefCell::new(Tried::default());
}

/// Regex Tester turned on or off.
pub fn set_on(on: bool) {
    TRIED.with_borrow_mut(|tried| {
        if tried.on != on {
            *tried = Tried {
                on,
                ..Tried::default()
            };
        }
    });
}

/// What the matches say, in a few lines.
pub fn said(tested: &Tested) -> String {
    let (found, count) = match tested {
        Err(error) => return t(format!("Not a pattern: {error}")),
        Ok((_, 0)) => return tr("No match.").to_owned(),
        Ok(found) => found,
    };
    let mut lines = vec![if *count == 1 {
        tr("1 match").to_owned()
    } else {
        t(format!("{count} matches"))
    }];
    for one in found.iter().take(8) {
        let mut line = format!("{}: “{}”", one.at, one.whole);
        for (number, group) in one.groups.iter().enumerate() {
            if let Some(group) = group {
                line.push_str("  #");
                line.push_str(&(number + 1).to_string());
                line.push_str("=“");
                line.push_str(group);
                line.push('”');
            }
        }
        lines.push(line);
    }
    if *count > 8 {
        lines.push("…".to_owned());
    }
    lines.join("\n")
}

/// Text was typed under a block: tried off the window's thread.
pub fn typed(block: String, typed: String) -> Task<Message> {
    TRIED.with_borrow_mut(|tried| {
        if tried.block != block || typed.is_empty() {
            tried.said.clear();
        }
        tried.block.clone_from(&block);
        tried.typed.clone_from(&typed);
    });
    if typed.is_empty() {
        return Task::none();
    }
    Task::perform(
        async move {
            let (pattern, text) = (block.clone(), typed.clone());
            let tested = tokio::task::spawn_blocking(move || core::test(&pattern, &text))
                .await
                .unwrap_or_else(|_| Err("it couldn't be run.".to_owned()));
            (block, typed, tested)
        },
        |(block, typed, tested)| Message::InspectTools(Event::RegexTested(block, typed, tested)),
    )
}

/// What came of a try, kept if it's still the one shown.
pub fn tested(block: &str, typed: &str, tested: &Tested) {
    TRIED.with_borrow_mut(|tried| {
        if tried.on && tried.block == block && tried.typed == typed {
            tried.said = said(tested);
        }
    });
}

/// What's said under the block now; none while it isn't the one tried.
#[cfg(test)]
pub fn shown(block: &str) -> Option<String> {
    TRIED.with_borrow(|tried| (tried.on && tried.block == block).then(|| tried.said.clone()))
}

/// The tester under the code block, while Regex Tester is on.
pub fn under<'a>(theme: &crate::theme::Theme, block: String) -> Option<Element<'a, Message>> {
    TRIED.with_borrow(|tried| {
        if !tried.on {
            return None;
        }
        let mine = tried.block == block;
        let value = if mine { tried.typed.as_str() } else { "" };
        let field = text_input(tr("Text to try the pattern on"), value)
            .size(14)
            .padding([6, 10])
            .style(backcord_iced_kit::controls::field_style(
                theme,
                theme.sunken,
                true,
            ))
            .on_input(move |typed| Message::InspectTools(Event::RegexTyped(block.clone(), typed)));
        let mut under = column![field].spacing(4);
        if mine && !tried.said.is_empty() {
            under = under.push(
                text(tried.said.clone())
                    .size(13)
                    .font(iced::Font::MONOSPACE)
                    .color(theme.secondary),
            );
        }
        Some(under.into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_are_said_in_lines() {
        let tested = core::test("(a)(z)?", "xa a");
        assert_eq!(said(&tested), "2 matches\n1: “a”  #1=“a”\n3: “a”  #1=“a”");
        assert_eq!(said(&core::test("q", "x")), "No match.");
        assert!(said(&core::test("(", "x")).starts_with("Not a pattern: "));
    }
}
