//! What the plug-ins of settings/pages/inspect_tools_page.rs do, each in a file
//! of its own (inspect_tools_*.rs): this is their events, what they keep while
//! BACKCORD runs, and their clocks.

use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::settings::inspect_tools_page::{self as plugins, InspectTools};

#[derive(Clone, Debug)]
pub enum Event {
    /// Regex Tester: text typed under a block, and what its pattern found.
    RegexTyped(String, String),
    RegexTested(String, String, crate::regex_tester::Tested),
    /// Bot Stats' clock, and its Refresh.
    BotTick,
    /// Bot API Explorer: Send, what came, and Copy Answer.
    ApiSend,
    ApiCame(Result<backcord_core::backcord_discord::bot_api::Answer, String>),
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
    /// Show Changes' and Message Compare's dialog (`message_changes.rs`).
    Words(crate::message_changes::Event),
    /// Reply Chain's panel (`reply_chain.rs`).
    Chain(crate::reply_chain::Event),
    /// Spotify Lyrics Status: its clock, and a song's words (by the
    /// song's key).
    /// System Media Controls: its dialog's clock, and a button of it.
    MediaTick,
    Media(backcord_core::local_media::Control),
    LyricsTick,
    LyricsCame(
        String,
        Result<Vec<backcord_core::lyrics_status::Line>, String>,
    ),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Bot API Explorer: a call is out.
    pub api_busy: bool,
    /// Image Compare's pictures and dialog.
    pub compare: crate::image_compare::Compare,
    /// Message Compare's message picked, and its dialog and Show Changes'.
    pub words: crate::message_changes::State,
    /// Reply Chain's messages, laid out.
    pub chain: crate::reply_chain::State,
    /// Spotify Lyrics Status: the song followed and its words.
    pub lyrics: crate::lyrics_status::Lyrics,
}

pub fn on(prefs: &Prefs, plugin: InspectTools) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Whether System Media Controls follows the players of this PC: on, in
/// the main window.
pub fn media(prefs: &Prefs) -> bool {
    on(prefs, InspectTools::MediaControls) && !crate::chatwin::is_child()
}

/// Their clocks, while on.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let mut subscriptions = Vec::new();
    // Bot Stats reads again every two seconds while its dialog shows.
    if stats_look(app).is_some() {
        subscriptions.push(
            iced::time::every(std::time::Duration::from_secs(2))
                .map(|_| Message::InspectTools(Event::BotTick)),
        );
    }
    subscriptions.extend(crate::lyrics_status::subscription(app));
    // System Media Controls' dialog follows the player.
    if on(prefs, InspectTools::MediaControls) && dialog_shows(app, InspectTools::MediaControls) {
        subscriptions.push(media_ticks(backcord_core::local_media::version()));
    }
    subscriptions
}

/// What the player plays: the window, which shows it as it was at `shown`, is
/// woken as it's something else.
pub(crate) fn media_ticks(shown: u64) -> Subscription<Message> {
    Subscription::run_with(shown, |&shown| {
        iced::futures::stream::once(backcord_core::local_media::changed_from(shown))
    })
    .map(|_| Message::InspectTools(Event::MediaTick))
}

/// Bot Stats' numbers read again, while its dialog shows.
pub fn stats_look(app: &App) -> Option<Message> {
    let shows =
        on(&app.layout.prefs, InspectTools::BotStats) && dialog_shows(app, InspectTools::BotStats);
    shows.then_some(Message::InspectTools(Event::BotTick))
}

/// Whether Settings, in a window that shows, has the plug-in's dialog.
fn dialog_shows(app: &App, plugin: InspectTools) -> bool {
    let settings = app.win.settings.get().filter(|_| app.window_shows());
    settings.is_some_and(|settings| {
        settings.extra_open() == Some(crate::settings::Extra::InspectTools(plugin))
    })
}

/// After each change: what they follow.
pub fn sync(app: &mut App) {
    crate::timeline::vim::follow(&app.layout.prefs);
    crate::regex_tester::set_on(on(&app.layout.prefs, InspectTools::RegexTester));
    crate::lyrics_status::sync(app);
    // Image Compare turned off lets its pictures go, and its dialog.
    let compare = &app.inspect_tools.compare;
    if (compare.first.is_some() || compare.second.is_some())
        && !on(&app.layout.prefs, InspectTools::ImageCompare)
    {
        app.inspect_tools.compare = crate::image_compare::Compare::default();
    }
    crate::message_changes::sync(app);
    crate::reply_chain::sync(app);
    backcord_core::mpris::set_on(media(&app.layout.prefs));
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::RegexTyped(block, typed) => {
            if !on(&app.layout.prefs, InspectTools::RegexTester) {
                return Task::none();
            }
            crate::regex_tester::typed(block, typed)
        }
        Event::RegexTested(block, typed, tested) => {
            crate::regex_tester::tested(&block, &typed, &tested);
            Task::none()
        }
        Event::BotTick => {
            if !on(&app.layout.prefs, InspectTools::BotStats) {
                return Task::none();
            }
            crate::bot_tools::tick(app)
        }
        Event::ApiSend => {
            if !on(&app.layout.prefs, InspectTools::ApiExplorer) {
                return Task::none();
            }
            crate::bot_tools::send(app)
        }
        Event::ApiCame(came) => crate::bot_tools::came(app, came),
        Event::CompareCame(item, index, came) => {
            crate::image_compare::came(app, &item, index, came);
            Task::none()
        }
        Event::CompareSplit(split) => {
            crate::image_compare::split(app, split);
            Task::none()
        }
        Event::CompareSwap => {
            crate::image_compare::swap(app);
            Task::none()
        }
        Event::CompareClose => {
            crate::image_compare::close(app);
            Task::none()
        }
        Event::Words(event) => crate::message_changes::update(app, event),
        Event::Chain(event) => crate::reply_chain::update(app, event),
        Event::MediaTick => Task::none(),
        Event::Media(control) => {
            if media(&app.layout.prefs) {
                backcord_core::local_media::control(control);
            }
            Task::none()
        }
        Event::LyricsTick => crate::lyrics_status::tick(app, backcord_core::clock::now_ms()),
        Event::LyricsCame(key, came) => {
            crate::lyrics_status::came(app, &key, came);
            Task::none()
        }
        Event::ApiCopy => iced::clipboard::write(
            plugins::text_of(&app.layout.prefs, crate::bot_tools::API_ANSWER).to_owned(),
        ),
    }
}
