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
    let in_voice = app.client.state().voice.active() && voice_automations().any();
    let wanted = in_voice
        || leaving_soon()
        || risky_on(&app.layout.prefs, Risky::HopOn)
        || automate::mass_progress().running;
    wanted.then(|| iced::time::every(Duration::from_millis(500)).map(|_| Message::RiskyTick))
}

pub fn tick(app: &mut App) -> Task<Message> {
    for page in automate::take_hops() {
        tracing::info!("Hop On: opening a page a message matched");
        crate::browser::open(&page);
    }
    if app.client.state().voice.active() || leaving_soon() {
        app.client.dispatch(Action::VoiceAutomationsTick);
    }
    Task::none()
}
