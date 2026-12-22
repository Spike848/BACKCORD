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
    /// Bot Stats' clock, and its Refresh.
    BotTick,
    /// Bot API Explorer: Send, what came, and Copy Answer.
    ApiSend,
    ApiCame(Result<backcord_core::backcord_discord::mq5_bot_api::Answer, String>),
    ApiCopy,
    /// Image Compare: a picture's own file came (of this message and
    /// place); the slider, Swap and Close.
    CompareCame(
        String,
        usize,
        Result<std::sync::Arc<backcord_core::chat::Picture>, String>,
    ),
    CompareSplit(u32),
    CompareSwap,
    CompareClose,
    /// Spotify Lyrics Status: its clock, and a song's words (by the
    /// song's key).
    /// System Media Controls: its dialog's clock, and a button of it.
    MediaTick,
    Media(backcord_core::local_media::Control),
    LyricsTick,
    LyricsCame(String, Result<Vec<backcord_core::mq5_lyrics::Line>, String>),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Bot API Explorer: a call is out.
    pub api_busy: bool,
    /// Image Compare's pictures and dialog.
    pub compare: crate::mq5_compare::Compare,
    /// Spotify Lyrics Status: the song followed and its words.
    pub lyrics: crate::mq5_lyrics::Lyrics,
}

pub fn on(prefs: &Prefs, plugin: Mq5) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Whether System Media Controls follows the players of this PC: on, in
/// the main window.
pub fn media(prefs: &Prefs) -> bool {
    on(prefs, Mq5::MediaControls) && !crate::chatwin::is_child()
}

/// Their clocks, while on.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let mut subscriptions = Vec::new();
    // Bot Stats reads again every two seconds while its dialog is open.
    if on(prefs, Mq5::BotStats) && dialog_open(app, Mq5::BotStats) {
        subscriptions.push(
            iced::time::every(std::time::Duration::from_secs(2))
                .map(|_| Message::Mq5(Event::BotTick)),
        );
    }
    subscriptions.extend(crate::mq5_lyrics::subscription(app));
    // System Media Controls' dialog follows the player each second.
    if on(prefs, Mq5::MediaControls) && dialog_open(app, Mq5::MediaControls) {
        subscriptions.push(
            iced::time::every(std::time::Duration::from_secs(1))
                .map(|_| Message::Mq5(Event::MediaTick)),
        );
    }
    subscriptions
}

/// Whether Settings shows the plug-in's dialog.
fn dialog_open(app: &App, plugin: Mq5) -> bool {
    app.win
        .settings
        .get()
        .is_some_and(|settings| settings.extra_open() == Some(crate::settings::Extra::Mq5(plugin)))
}

/// After each change: what they follow.
pub fn sync(app: &mut App) {
    crate::mq5_regex::set_on(on(&app.layout.prefs, Mq5::RegexTester));
    crate::mq5_lyrics::sync(app);
    // Image Compare turned off lets its pictures go, and its dialog.
    let compare = &app.mq5.compare;
    if (compare.first.is_some() || compare.second.is_some())
        && !on(&app.layout.prefs, Mq5::ImageCompare)
    {
        app.mq5.compare = crate::mq5_compare::Compare::default();
    }
    backcord_core::mq5_mpris::set_on(media(&app.layout.prefs));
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
        Event::BotTick => {
            if !on(&app.layout.prefs, Mq5::BotStats) {
                return Task::none();
            }
            crate::mq5_bot::tick(app)
        }
        Event::ApiSend => {
            if !on(&app.layout.prefs, Mq5::ApiExplorer) {
                return Task::none();
            }
            crate::mq5_bot::send(app)
        }
        Event::ApiCame(came) => crate::mq5_bot::came(app, came),
        Event::CompareCame(item, index, came) => {
            crate::mq5_compare::came(app, &item, index, came);
            Task::none()
        }
        Event::CompareSplit(split) => {
            crate::mq5_compare::split(app, split);
            Task::none()
        }
        Event::CompareSwap => {
            crate::mq5_compare::swap(app);
            Task::none()
        }
        Event::CompareClose => {
            crate::mq5_compare::close(app);
            Task::none()
        }
        Event::MediaTick => Task::none(),
        Event::Media(control) => {
            if media(&app.layout.prefs) {
                backcord_core::local_media::control(control);
            }
            Task::none()
        }
        Event::LyricsTick => crate::mq5_lyrics::tick(app, backcord_core::clock::now_ms()),
        Event::LyricsCame(key, came) => {
            crate::mq5_lyrics::came(app, &key, came);
            Task::none()
        }
        Event::ApiCopy => iced::clipboard::write(
            plugins::text_of(&app.layout.prefs, crate::mq5_bot::API_ANSWER).to_owned(),
        ),
    }
}
