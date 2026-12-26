//! The risky plug-ins' tick, as one needs it: Hop On's pages opened, the
//! voice automations' timers (Exit Sounds, Auto Mute, the second tries of
//! Auto Unmute, Anti-Disconnect and Anchor), each at its moment, and the
//! mass actions' progress shown as it goes.

use std::time::Duration;

use backcord_core::application::{Action, leaving_soon};
use backcord_core::backcord_discord::service::automate;
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::settings::{Risky, risky_on};

pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let mass = mass_count();
    let mass = mass.0.then(|| mass_ticks(mass));
    let hop = risky_on(&app.layout.prefs, Risky::HopOn)
        // Woken as a page comes, not twice a second.
        .then(|| Subscription::run(hops).map(|()| Message::RiskyTick));
    let due = app.client.app.voice_due().map(wake_at);
    let all: Vec<_> = [mass, hop, due].into_iter().flatten().collect();
    (!all.is_empty()).then(|| Subscription::batch(all))
}

/// How a mass action goes: whether one does, its steps done, refused and in
/// all.
pub(crate) type Count = (bool, usize, usize, usize);

fn mass_count() -> Count {
    let progress = automate::mass_progress();
    (
        progress.running,
        progress.done,
        progress.failed,
        progress.total,
    )
}

/// A mass action's progress, looked at twice a second while it goes: the
/// window, which shows `shown`, is woken once it's something else.
pub(crate) fn mass_ticks(shown: Count) -> Subscription<Message> {
    iced::time::every(Duration::from_millis(500))
        .with(shown)
        .filter_map(|(shown, _)| (mass_count() != shown).then_some(Message::RiskyTick))
}

/// One tick at a moment, in Unix ms; the number beside it tells the same
/// moment asked for again from the one that came.
pub(crate) fn wake_at(due: (u64, u64)) -> Subscription<Message> {
    Subscription::run_with(due, |&(at, _)| {
        iced::futures::stream::once(async move {
            let left = at.saturating_sub(backcord_core::clock::now_ms());
            tokio::time::sleep(Duration::from_millis(left)).await;
        })
    })
    .map(|()| Message::RiskyTick)
}

/// Each time Hop On may have a page to open.
fn hops() -> impl iced::futures::Stream<Item = ()> {
    iced::futures::stream::unfold((), |()| async {
        automate::hops_waiting().await;
        Some(((), ()))
    })
}

pub fn tick(app: &mut App) -> Task<Message> {
    for page in automate::take_hops() {
        tracing::info!("Hop On: opening a page a message matched");
        crate::browser::open(&page);
    }
    let state = app.client.state();
    if state.voice.active() || state.rejoining.is_some() || leaving_soon() {
        app.client.dispatch(Action::VoiceAutomationsTick);
    }
    Task::none()
}
