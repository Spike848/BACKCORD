//! The backend's events taken in a part at a time: all of them, once, in
//! the order they came.

use std::sync::{Arc, Mutex};

use backcord_core::chat::Event;

use super::preview;
use crate::app::Message;

fn said(words: &str) -> Event {
    Event::Error(words.into())
}

#[test]
fn a_part_leaves_the_rest_in_order() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.events_left
        .extend(["one", "two", "three"].map(|words| (generation, said(words))));
    for (words, left) in [("one", 2), ("two", 1), ("three", 0)] {
        app.take_left(|| true);
        assert_eq!(app.client.state().notice.as_deref(), Some(words));
        assert_eq!(app.events_left.len(), left);
    }
}

#[test]
fn a_new_batch_comes_after_what_is_left() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.events_left.push_back((generation, said("before")));
    app.take_in(generation, vec![said("after")]);
    assert!(app.events_left.is_empty());
    assert_eq!(app.client.state().notice.as_deref(), Some("after"));
}

#[test]
fn a_backend_that_ends_is_heard_to_its_last_word() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.events_left.push_back((generation, said("last")));
    let _ = app.update(Message::Stopped(generation));
    assert!(app.events_left.is_empty());
}

#[test]
fn what_a_replaced_backend_left_is_dropped() {
    let (mut app, _folder) = preview();
    let generation = app.backend_generation;
    app.events_left.push_back((generation, said("stale")));
    app.backend_generation += 1;
    let _ = app.update(Message::Events(
        generation + 1,
        Arc::new(Mutex::new(vec![said("fresh")])),
    ));
    let _ = app.update(Message::MoreEvents);
    assert!(app.events_left.is_empty());
    assert_eq!(app.client.state().notice.as_deref(), Some("fresh"));
}
