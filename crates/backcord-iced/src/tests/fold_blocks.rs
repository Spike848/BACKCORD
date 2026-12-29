//! Fold long code and quotes: each long code block or quote of a message
//! folds by itself (`markdown.rs`, `widgets::Fold`).

use std::{sync::Arc, time::Duration};

use backcord_core::chat::ChatMessage;

use super::{change, interact, preview, shows};
use crate::{
    app::{App, Message},
    message::{block_key, fold_key},
    timeline::Event,
    widgets::motion,
};

/// The open room holding one message, item "long", that says `body`.
fn saying(app: &mut App, body: String) {
    change(app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "long".into(),
            author: "Sam".into(),
            body,
            formatted: true,
            timestamp: 1,
            ..Default::default()
        })]);
    });
}

fn quote(lines: usize) -> String {
    let lines: Vec<String> = (1..=lines).map(|line| format!("> said {line}")).collect();
    lines.join("\n")
}

fn code(lines: usize) -> String {
    let lines: Vec<String> = (1..=lines).map(|line| format!("code {line}")).collect();
    format!("```\n{}\n```", lines.join("\n"))
}

/// The height the message's row was last laid out at.
fn laid(app: &mut App) -> f32 {
    interact(app, |_| {});
    crate::timeline::scroll::take_found(app);
    app.timeline.heights[0]
}

#[test]
fn long_code_and_quotes_show_whole_until_its_turned_on() {
    let (mut app, _folder) = preview();
    // A blank line between them would be part of the text after.
    saying(&mut app, format!("{}\nafter", quote(40)));
    assert!(!shows(&app, "Show more"));
    app.layout.prefs.fold_blocks = Some(true);
    assert!(shows(&app, "Show more"));
    assert!(shows(&app, "after"), "the rest of the message shows");
    // Three lines more than show folded aren't worth a click.
    saying(&mut app, quote(14));
    assert!(!shows(&app, "Show more"));
    saying(&mut app, code(14));
    assert!(!shows(&app, "Show more"));
}

#[test]
fn a_long_quote_opens_by_itself_and_folds_again() {
    let (mut app, _folder) = preview();
    motion::set_phoenix(false);
    app.layout.prefs.fold_blocks = Some(true);
    saying(&mut app, format!("{}\n\nbetween\n{}", quote(40), code(40)));
    let folded = laid(&mut app);
    interact(&mut app, |ui| {
        ui.click("Show more").expect("the quote's, the first");
    });
    assert!(app.timeline.revealed.contains(&block_key("long", 0)));
    assert_eq!(app.timeline.revealed.len(), 1, "the code stays folded");
    let open = laid(&mut app);
    assert!(open > folded + 300.0, "{open} px, was {folded}");
    assert!(shows(&app, "Show more"), "the code's");
    interact(&mut app, |ui| {
        ui.click("Show less").expect("the quote's");
    });
    assert!(app.timeline.revealed.is_empty());
    assert!((laid(&mut app) - folded).abs() < 1.0);
}

#[test]
fn a_long_code_block_shows_twelve_lines_and_then_all() {
    let (mut app, _folder) = preview();
    motion::set_phoenix(false);
    app.layout.prefs.fold_blocks = Some(true);
    saying(&mut app, code(12));
    let twelve = laid(&mut app);
    saying(&mut app, code(60));
    let folded = laid(&mut app);
    let more = folded - twelve;
    assert!((1.0..40.0).contains(&more), "Show more alone: {more} px");
    interact(&mut app, |ui| {
        ui.click("Show more").expect("Show more");
    });
    assert!(laid(&mut app) > folded + 400.0);
    assert!(shows(&app, "Show less"));
}

/// Opened in a message that is folded itself, it would be cut off again.
#[test]
fn a_block_opened_opens_the_long_message_its_in() {
    let (mut app, _folder) = preview();
    app.layout.prefs.fold_blocks = Some(true);
    app.layout.collapse_long = true;
    saying(&mut app, quote(40));
    let _ = app.update(Message::Timeline(Event::UnfoldBlock("long".into(), 0)));
    assert!(app.timeline.revealed.contains(&block_key("long", 0)));
    assert!(app.timeline.revealed.contains(&fold_key("long")));
}

/// While a block folds its message keeps its foot, and no other does.
#[test]
fn a_message_is_held_by_its_foot_while_a_block_folds() {
    let (mut app, _folder) = preview();
    app.layout.prefs.fold_blocks = Some(true);
    saying(&mut app, quote(40));
    let press = || Message::Timeline(Event::UnfoldBlock("long".into(), 0));
    let _ = app.update(press());
    assert!(!app.timeline.holds_foot("long"), "opened, by its top");
    let _ = app.update(press());
    assert!(app.timeline.holds_foot("long"));
    assert!(!app.timeline.holds_foot("another"));
    // Not once it's done.
    let folded = app.timeline.folded.as_mut().expect("just folded");
    folded.1 -= Duration::from_secs(2);
    assert!(!app.timeline.holds_foot("long"));
}
