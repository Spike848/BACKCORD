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
    if automate::mass_progress().running {
        return Some(iced::time::every(Duration::from_millis(500)).map(|_| Message::RiskyTick));
    }
    let hop = risky_on(&app.layout.prefs, Risky::HopOn)
        // Woken as a page comes, not twice a second.
        .then(|| Subscription::run(hops).map(|()| Message::RiskyTick));
    let due = app.client.app.voice_due().map(wake_at);
    match (hop, due) {
        (Some(hop), Some(due)) => Some(Subscription::batch([hop, due])),
        (hop, due) => hop.or(due),
    }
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
