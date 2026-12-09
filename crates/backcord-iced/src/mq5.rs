//! What the plug-ins of settings/pages/mq5_plugins.rs do, each in a file
//! of its own (mq5_*.rs): this is their events, what they keep while
//! BACKCORD runs, and their clocks.

use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::settings::mq5_plugins::{self as plugins, Mq5};

#[derive(Clone, Debug)]
pub enum Event {
    /// Regex Tester: text typed under a block, and what its pattern found.
    RegexTyped(String, String),
    RegexTested(String, String, crate::mq5_regex::Tested),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {}

pub fn on(prefs: &Prefs, plugin: Mq5) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Their clocks, while on.
pub fn subscriptions(_app: &App) -> Vec<Subscription<Message>> {
    Vec::new()
}

/// After each change: what they follow.
pub fn sync(app: &mut App) {
    crate::mq5_regex::set_on(on(&app.layout.prefs, Mq5::RegexTester));
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::RegexTyped(block, typed) => {
            if !on(&app.layout.prefs, Mq5::RegexTester) {
                return Task::none();
            }
            crate::mq5_regex::typed(block, typed)
        }
        Event::RegexTested(block, typed, tested) => {
            crate::mq5_regex::tested(&block, &typed, &tested);
            Task::none()
        }
    }
}
