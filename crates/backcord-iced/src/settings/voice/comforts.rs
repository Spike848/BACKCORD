//! Voice & video's comforts for calls, shown in Advanced mode: the order of
//! devices to take as they're plugged in or out (`call::new_device` takes
//! them), and hearing five seconds of the microphone through each noise
//! suppressor (`backcord_core::noise_trial`).

use backcord_core::noise_trial::{State, Trial};
use backcord_iced_kit::i18n::{t, tr};

use super::*;
use crate::layout::RankedDevice;

/// The suppressors' names, in [`SUPPRESSORS`]' order.
const NAMES: [&str; 3] = ["DeepFilterNet", "RNNoise", "Off"];

/// A change to one of the two orders: the microphones', or the speakers'
/// for [`Drop::Speaker`].
#[derive(Clone, Copy, Debug)]
pub enum Order {
    /// The device at this place of those listed goes last.
    Add(usize),
    /// The one at this rank goes before the one over it, or after the one
    /// under it.
    Up(usize),
    Down(usize),
    Remove(usize),
}

/// Whether a device can be ranked: the system's own default, which stands
/// for another one, can't.
fn ranks(device: &backcord_core::voice::Device) -> bool {
    !device.id.is_empty() && !device.name.starts_with("default: ")
}

impl Settings {
    /// Changes the order of the microphones or the speakers, and keeps it.
    /// The devices in use stay until one is plugged in or out.
    pub(super) fn order_devices(drop: Drop, change: Order, cx: &mut Cx<'_>) {
        let state = &cx.client.app.state.voice;
        let (devices, order, key) = if drop == Drop::Speaker {
            (
                &state.speakers,
                &mut cx.layout.voice.speaker_order,
                "speaker_order",
            )
        } else {
            (
                &state.microphones,
                &mut cx.layout.voice.microphone_order,
                "microphone_order",
            )
        };
        match change {
            Order::Add(at) => {
                if let Some(device) = devices.get(at)
                    && order.iter().all(|ranked| ranked.id != device.id)
                {
                    order.push(RankedDevice {
                        id: device.id.clone(),
                        name: device.name.clone(),
                    });
                }
            }
            Order::Up(at) if at > 0 && at < order.len() => order.swap(at - 1, at),
            Order::Down(at) if at + 1 < order.len() => order.swap(at, at + 1),
            Order::Remove(at) if at < order.len() => {
                order.remove(at);
            }
            Order::Up(_) | Order::Down(_) | Order::Remove(_) => {}
        }
        crate::layout::store(cx.client.root(), key, &*order);
    }

    /// Records the microphone to compare the suppressors on: out of a call,
    /// and where Hardening lets the microphone open. The mic test ends.
    pub(super) fn record_trial(&mut self, cx: &mut Cx<'_>) {
        if cx.state().voice.active() {
            return;
        }
        if let Some(why) = backcord_core::hardening::mic_refusal(false) {
            cx.client.app.state.notice = Some(tr(why).to_owned());
            return;
        }
        self.end_mic_test(cx);
        self.meter_gate(cx);
        self.voice.trial = Some(Trial::record(cx.state().voice.microphone.clone()));
    }

    /// Plays the recording through the suppressor at `index` of
    /// [`SUPPRESSORS`], or stops it if that one plays.
    pub(super) fn play_trial(&self, index: usize, cx: &Cx<'_>) {
        let suppressor = SUPPRESSORS[index.min(SUPPRESSORS.len() - 1)];
        let Some(trial) = &self.voice.trial else {
            return;
        };
        if trial.state() == State::Playing(suppressor) {
            trial.stop();
        } else if !cx.state().voice.active() {
            trial.play(suppressor, cx.state().voice.speaker.clone());
        }
    }

    /// The recording goes as a call begins, and one going on as Hardening
    /// stops allowing the microphone.
    pub(super) fn trial_sync(&mut self, cx: &mut Cx<'_>) {
        let Some(trial) = &self.voice.trial else {
            return;
        };
        let active = cx.state().voice.active();
        let refused = || {
            trial.state() == State::Recording
                && backcord_core::hardening::mic_refusal(active).is_some()
        };
        if active || refused() {
            self.voice.trial = None;
            cx.touch();
        }
    }
}

impl<'a> Page<'a> {
    /// The two orders, beside each other where there's room.
    pub(super) fn device_order(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let state = &self.cx.state.voice;
        let voice = &self.cx.layout.voice;
        let microphones = self.order(
            Drop::Microphone,
            tr("Microphones"),
            &voice.microphone_order,
            &state.microphones,
        );
        let speakers = self.order(
            Drop::Speaker,
            tr("Speakers"),
            &voice.speaker_order,
            &state.speakers,
        );
        form::group([
            form::heading(look.theme, tr("DEVICE ORDER")),
            form::note(
                look.theme,
                tr(
                    "As a device is plugged in or out, and as BACKCORD starts, the first one of the list that's connected is taken, without asking. One you choose by hand stays until then. With an empty list, BACKCORD asks as usual.",
                ),
            ),
            if crate::settings::narrow(self.cx.look.window) {
                form::group([microphones, speakers])
            } else {
                form::halves(microphones, speakers)
            },
        ])
    }

    /// One order: the devices ranked, each with its buttons, then those
    /// connected that aren't, to add.
    fn order(
        self,
        drop: Drop,
        name: &'static str,
        order: &'a [RankedDevice],
        devices: &'a [backcord_core::voice::Device],
    ) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let send = move |change| voice_message(Event::Order(drop, change));
        let mut parts: Vec<Element<'a, Message>> = vec![
            text(name)
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
                .width(Length::Fill)
                .into(),
        ];
        for (at, ranked) in order.iter().enumerate() {
            let here = devices
                .iter()
                .any(|device| device.id == ranked.id || device.name == ranked.name);
            let (said, ink) = if here {
                (format!("{}. {}", at + 1, ranked.name), theme.text)
            } else {
                let away = t(format!("{} (not connected)", ranked.name));
                (format!("{}. {away}", at + 1), theme.muted)
            };
            parts.push(
                row![
                    text(said).size(14).color(ink).width(Length::Fill),
                    look.icon_button(
                        Icon::ChevronUp,
                        tr("Move Up"),
                        (at > 0).then(|| send(Order::Up(at))),
                    ),
                    look.icon_button(
                        Icon::ChevronDown,
                        tr("Move Down"),
                        (at + 1 < order.len()).then(|| send(Order::Down(at))),
                    ),
                    look.icon_button(Icon::X, tr("Remove"), send(Order::Remove(at))),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        let listed = |device: &backcord_core::voice::Device| {
            order
                .iter()
                .any(|ranked| ranked.id == device.id || ranked.name == device.name)
        };
        for (at, device) in devices.iter().enumerate() {
            if !ranks(device) || listed(device) {
                continue;
            }
            parts.push(
                row![
                    text(device.name.as_str())
                        .size(14)
                        .color(theme.muted)
                        .width(Length::Fill),
                    action(theme, tr("Add"), Kind::Plain, Some(send(Order::Add(at)))).small(),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        form::group(parts)
    }

    /// Hear the difference: five seconds recorded on a click, then played
    /// through each suppressor.
    pub(super) fn hear_difference(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let state = self.s.voice.trial.as_ref().map(Trial::state);
        let in_call = self.cx.state.voice.active();
        let recording = state == Some(State::Recording);
        let recorded = matches!(
            state,
            Some(State::Ready | State::Playing(_) | State::Unplayable)
        );
        let mut buttons: Vec<Element<'a, Message>> = vec![
            action(
                theme,
                tr(if recording {
                    "Recording: say something..."
                } else if recorded {
                    "Record again"
                } else {
                    "Record 5 seconds"
                }),
                Kind::Plain,
                (!in_call && !recording).then(|| voice_message(Event::RecordTrial)),
            )
            .small()
            .into(),
        ];
        if recorded {
            for (index, name) in NAMES.into_iter().enumerate() {
                let playing = state == Some(State::Playing(SUPPRESSORS[index]));
                buttons.push(
                    action(
                        theme,
                        tr(name),
                        if playing { Kind::Primary } else { Kind::Plain },
                        Some(voice_message(Event::PlayTrial(index))),
                    )
                    .small()
                    .into(),
                );
            }
            buttons.push(
                action(
                    theme,
                    tr("Delete recording"),
                    Kind::Ghost,
                    Some(voice_message(Event::ForgetTrial)),
                )
                .small()
                .into(),
            );
        }
        let mut parts = vec![
            form::heading(theme, tr("HEAR THE DIFFERENCE")),
            form::note(
                theme,
                tr(
                    "Records 5 seconds of your microphone, then plays them through each noise suppression, at the strength chosen: click one to hear it, and again to stop. The recording stays in memory alone, and goes as you leave this page.",
                ),
            ),
            form::buttons(buttons),
        ];
        let trouble = match state {
            _ if in_call => Some(tr("You're in a call: this works outside one.")),
            Some(State::Failed) => Some(tr("BACKCORD can't read this microphone.")),
            Some(State::Unplayable) => Some(tr("BACKCORD can't play your voice back.")),
            _ => None,
        };
        parts.extend(trouble.map(|said| form::note_in(said, theme.text)));
        form::group(parts)
    }
}
