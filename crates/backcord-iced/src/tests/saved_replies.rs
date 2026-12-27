//! Saved replies with blanks in the composers: put in by a Chat Button or by
//! Enter, Tab from one blank to the next, and Enter held while one is left.

use iced::widget::Id;

use super::{change, interact, preview, shows};
use crate::{
    app::{App, Message},
    composer::{Event, Writing, writing},
    field,
};

const REPLY: &str = "Hi {who}, {what} ships {day}";

/// The preview's Custom Commands set to `written`, with their buttons and
/// their blanks on.
fn replies(app: &mut App, written: &str) {
    let prefs = &mut app.layout.prefs;
    prefs.custom_commands = Some(written.into());
    prefs.custom_commands_on = Some(true);
    prefs.chat_buttons = Some(true);
    prefs.reply_blanks = Some(true);
    crate::settings::apply_compose_plus(&app.layout.prefs);
}

/// A key's event from the composer `which`.
fn key(app: &mut App, which: Writing, event: field::Event) {
    let _ = app.update(Message::Write(Event::Field(which, event)));
}

/// Types `words` over what's selected in the composer `which`.
fn fill(app: &mut App, which: Writing, words: &str) {
    crate::composer::insert(app, which, words);
}

fn selected(app: &App, which: Writing) -> Option<String> {
    writing(app.ctx(), which).selection()
}

#[test]
fn a_chat_button_with_blanks_fills_the_composer_and_sends_once_filled() {
    let (mut app, _folder) = preview();
    replies(&mut app, &format!("ship = {REPLY}; bye = See you"));
    let which = Writing::Draft;
    let before = app.client.state().messages.len();
    interact(&mut app, |ui| {
        ui.click("/ship").expect("the button");
    });
    assert_eq!(app.client.state().messages.len(), before, "nothing goes");
    assert_eq!(app.client.state().draft(), REPLY);
    assert_eq!(selected(&app, which).as_deref(), Some("{who}"));
    // Tab goes round them, and Shift+Tab back.
    for (back, blank) in [
        (false, "{what}"),
        (false, "{day}"),
        (false, "{who}"),
        (true, "{day}"),
        (false, "{who}"),
    ] {
        key(&mut app, which, field::Event::Tab(back));
        assert_eq!(selected(&app, which).as_deref(), Some(blank));
    }
    fill(&mut app, which, "Ann");
    // Enter with some left goes to the first of them.
    key(&mut app, which, field::Event::Send);
    assert_eq!(app.client.state().messages.len(), before);
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Fill in {what} first, or delete it.")
    );
    assert_eq!(selected(&app, which).as_deref(), Some("{what}"));
    fill(&mut app, which, "it");
    key(&mut app, which, field::Event::Tab(false));
    fill(&mut app, which, "today");
    key(&mut app, which, field::Event::Send);
    let sent = app.client.state().messages.last().expect("sent").clone();
    assert_eq!(sent.body, "Hi Ann, it ships today");
    // One without blanks goes at once.
    interact(&mut app, |ui| {
        ui.click("/bye").expect("the button");
    });
    let sent = app.client.state().messages.last().expect("sent").clone();
    assert_eq!(sent.body, "See you");
}

#[test]
fn a_saved_reply_goes_in_beside_what_was_written() {
    let (mut app, _folder) = preview();
    replies(&mut app, "ship = Hi {who}");
    let which = Writing::Draft;
    crate::composer::replace_text(&mut app, which, "Hello. ".into(), 7);
    interact(&mut app, |ui| {
        ui.click("/ship").expect("the button");
    });
    assert_eq!(app.client.state().draft(), "Hello. Hi {who}");
    assert_eq!(selected(&app, which).as_deref(), Some("{who}"));
}

#[test]
fn enter_on_a_saved_replys_name_puts_it_in_and_braces_of_ones_own_go() {
    let (mut app, _folder) = preview();
    replies(&mut app, "ship = Hi {who}");
    let which = Writing::Draft;
    let before = app.client.state().messages.len();
    crate::composer::replace_text(&mut app, which, "/ship".into(), 5);
    key(&mut app, which, field::Event::Send);
    assert_eq!(app.client.state().messages.len(), before);
    assert_eq!(app.client.state().draft(), "Hi {who}");
    assert!(crate::saved_replies::filling(app.ctx(), which));
    // Emptied, its blanks are forgotten: braces written by hand are text.
    crate::composer::replace_text(&mut app, which, String::new(), 0);
    crate::composer::replace_text(&mut app, which, "a {who}".into(), 7);
    assert!(!crate::saved_replies::filling(app.ctx(), which));
    key(&mut app, which, field::Event::Send);
    let sent = app.client.state().messages.last().expect("sent").clone();
    assert_eq!(sent.body, "a {who}");
}

/// A draft half filled, back after a restart, which nothing here put in.
#[test]
fn a_draft_that_came_back_still_waits_for_its_blanks() {
    let (mut app, _folder) = preview();
    replies(&mut app, "ship = Hi {who}, {what} ships");
    let which = Writing::Draft;
    let before = app.client.state().messages.len();
    crate::composer::replace_text(&mut app, which, "Hi Ann, {what} ships".into(), 0);
    key(&mut app, which, field::Event::Send);
    assert_eq!(app.client.state().messages.len(), before);
    assert_eq!(selected(&app, which).as_deref(), Some("{what}"));
}

#[test]
fn a_half_filled_reply_isnt_scheduled() {
    use backcord_core::application::{Action, ScheduleAction};
    // Its messages came: until then nothing can be written, nor scheduled.
    let (mut app, _folder) = super::writing::in_general(0);
    replies(&mut app, "ship = Hi {who}, {what} ships");
    let half = "Hi Ann, {what} ships".to_owned();
    crate::composer::replace_text(&mut app, Writing::Draft, half, 0);
    app.client.dispatch(Action::Schedule(ScheduleAction::Open));
    assert!(crate::saved_replies::held_from_schedule(&mut app));
    let dialog = app.client.state().scheduled.dialog.as_ref().expect("open");
    assert!(dialog.error.is_some());
}

#[test]
fn the_composer_beside_fills_its_own() {
    let (mut app, _folder) = super::threads::thread_beside();
    replies(&mut app, "ship = Hi {who}, {what}");
    let which = Writing::Aside;
    crate::composer::replace_text(&mut app, which, "/ship Ann".into(), 9);
    key(&mut app, which, field::Event::Send);
    assert_eq!(app.client.state().aside_draft(), "Hi Ann, {what}");
    assert_eq!(selected(&app, which).as_deref(), Some("{what}"));
    assert!(!crate::saved_replies::filling(app.ctx(), Writing::Draft));
}

/// With the switch off, braces are text and the button sends, as ever.
#[test]
fn off_a_saved_text_goes_as_it_is_written() {
    let (mut app, _folder) = preview();
    replies(&mut app, "ship = Hi {who}");
    app.layout.prefs.reply_blanks = None;
    crate::settings::apply_compose_plus(&app.layout.prefs);
    change(&mut app, |_| {});
    assert!(shows(&app, "/ship"));
    interact(&mut app, |ui| {
        ui.click("/ship").expect("the button");
        ui.click(Id::new(crate::composer::COMPOSER))
            .expect("the composer");
    });
    let sent = app.client.state().messages.last().expect("sent").clone();
    assert_eq!(sent.body, "Hi {who}");
}
