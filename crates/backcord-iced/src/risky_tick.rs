//! The risky plug-ins' tick, while one needs it: Hop On's pages opened,
//! the voice automations' timers (Exit Sounds, Auto Mute), and the mass
//! actions' progress shown as it goes.

use std::time::Duration;

use backcord_core::application::{Action, leaving_soon, voice_automations};
use backcord_core::backcord_discord::service::automate;
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::settings::{Risky, risky_on};

pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let state = app.client.state();
    // Auto Unmute and Anti-Disconnect try again as it ticks, until done.
    let in_voice = state.voice.active() && (voice_automations().any() || state.auto_unmute);
    let timed = in_voice
        || state.rejoining.is_some()
        || leaving_soon()
        || automate::mass_progress().running;
    if timed {
        Some(iced::time::every(Duration::from_millis(500)).map(|_| Message::RiskyTick))
    } else if risky_on(&app.layout.prefs, Risky::HopOn) {
        // Hop On alone: woken as a page comes, not twice a second.
        Some(Subscription::run(hops).map(|()| Message::RiskyTick))
    } else {
        None
    }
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
