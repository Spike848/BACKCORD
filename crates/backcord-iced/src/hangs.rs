//! Tells `backcord_core::hang_watch` what the window's thread is at, so that
//! it notes when the window stops answering: the event loop says the steps
//! (`iced_runtime::work`), the root the kind of each message it takes in.
//! Settings' Performance lists what it noted (`settings/pages/usage.rs`), and
//! what `backcord_core::slow_frames` did (`settings/pages/slow_frames_page.rs`),
//! which `perf.rs` tells of late frames.

use std::path::Path;

use backcord_core::{
    hang_watch::{self, Step},
    slow_frames,
};
use iced_runtime::work::{self, Watch};

use crate::app::{App, Message};

/// Watches this thread's windows, with the files of what's noted in the data
/// folder `root`.
pub fn install(root: &Path) {
    if hang_watch::install(root, crate::build().summary) {
        work::install(Watch {
            begins: hang_watch::begins,
            step: |step| hang_watch::step(known(step), ""),
            ends: hang_watch::ends,
        });
    }
    // A chat window has the main one's data folder, whose file it would undo.
    if !crate::chatwin::is_child() {
        slow_frames::start(root, crate::build().summary, card);
    }
}

/// What draws the window.
fn card() -> String {
    if !crate::renderer::gpu() {
        return slow_frames::PROCESSOR.to_owned();
    }
    iced_wgpu::ADAPTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn known(step: work::Step) -> Step {
    match step {
        work::Step::Event => Step::Event,
        work::Step::Message => Step::Message,
        work::Step::Subscriptions => Step::Subscriptions,
        work::Step::View => Step::View,
        work::Step::Layout => Step::Layout,
        work::Step::Draw => Step::Draw,
        work::Step::Present => Step::Present,
        work::Step::Action => Step::Action,
        work::Step::Window => Step::Window,
    }
}

/// `message` is taken in from now on: its kind alone is told.
pub fn takes(message: &Message) {
    hang_watch::step(Step::Message, message.name());
}

/// After a message: whether a window shows.
pub fn follow(app: &App) {
    let others = app.others_show();
    hang_watch::set_unseen(!app.window_shows() && !others);
    // One another covers is drawn once a second.
    crate::perf::set_unseen((!app.window_shows() || app.shell.unseen) && !others);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_messages_kind_says_nothing_of_what_it_holds() {
        for (message, kind) in [
            (Message::Nothing, "Nothing"),
            (Message::Control("a secret".into()), "Control"),
            (
                Message::PersonMenu("123456789".into(), iced::Point::ORIGIN),
                "PersonMenu",
            ),
            (
                Message::LinkingEnded {
                    qr: true,
                    generation: 3,
                },
                "LinkingEnded",
            ),
            (
                Message::Settings(crate::settings::Event::Search("a secret".into())),
                "Settings",
            ),
        ] {
            assert_eq!(message.name(), kind);
        }
    }
}
