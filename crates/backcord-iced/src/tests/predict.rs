//! Word Suggestions: off by default; on, words show over the composer as
//! it's written in, learned from this account's messages too, and a click
//! puts one in with a space after it.

use super::{preview, shows};
use crate::{
    app::Message,
    composer::{self, Event, Writing},
    predict,
};

#[test]
fn words_show_over_the_composer_and_a_click_puts_one_in() {
    let (mut app, _folder) = preview();
    composer::replace_text(&mut app, Writing::Draft, "come ".into(), 5);
    assert!(predict::shown(app.ctx()).is_empty(), "off by default");
    app.layout.prefs.word_suggestions = Some(true);
    composer::replace_text(&mut app, Writing::Draft, "come ".into(), 5);
    let words = predict::shown(app.ctx());
    assert_eq!(words.first().map(String::as_str), Some("stai"), "{words:?}");
    assert!(shows(&app, "stai"));
    let _ = app.update(Message::Write(Event::Predict("stai".into())));
    assert_eq!(app.client.state().draft(), "come stai ");
    // A word half typed is finished in its place.
    composer::replace_text(&mut app, Writing::Draft, "ci vedi".into(), 7);
    assert_eq!(
        predict::shown(app.ctx()).first().map(String::as_str),
        Some("vediamo")
    );
    let _ = app.update(Message::Write(Event::Predict("vediamo".into())));
    assert_eq!(app.client.state().draft(), "ci vediamo ");
    // Typed in capitals, the word is put in in capitals.
    composer::replace_text(&mut app, Writing::Draft, "CI VED".into(), 6);
    let words = predict::shown(app.ctx());
    assert_eq!(
        words.first().map(String::as_str),
        Some("VEDIAMO"),
        "{words:?}"
    );
    let _ = app.update(Message::Write(Event::Predict("VEDIAMO".into())));
    assert_eq!(app.client.state().draft(), "CI VEDIAMO ");
}
