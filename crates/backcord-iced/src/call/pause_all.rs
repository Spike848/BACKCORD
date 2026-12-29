//! Everything this account sends in a call off at once: the camera and the
//! microphone off, the stream paused on its still picture; and the same press
//! again, only what that changed as it was. The keybind "Pause Camera, Mic
//! and Stream", and the dock's button while its plug-in is on
//! (`settings/pages/call_rules_page.rs`). What was off before is left off,
//! and what the person turns on again by hand meanwhile isn't touched any more.
//! The microphone goes off and comes back without Mute's sounds.

use backcord_core::{
    application::Action,
    voice::{CameraPhase, Command, Phase},
};
use iced::Task;

use crate::app::{App, Message};

/// What was done to the camera, the microphone or the stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    /// Nothing, or it has been turned on by hand since.
    #[default]
    Left,
    /// Told to go off; the call hasn't said yet that it is.
    Told,
    /// Off, by this.
    Off,
}

impl Part {
    fn told(on: bool) -> Self {
        if on { Self::Told } else { Self::Left }
    }

    /// The call says it's `off`, or on.
    fn follow(&mut self, off: bool) {
        *self = match (*self, off) {
            (Self::Told, true) => Self::Off,
            (Self::Off, false) => Self::Left,
            (part, _) => part,
        };
    }

    fn ours(self) -> bool {
        self != Self::Left
    }
}

/// What a press turned off, for the next to undo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paused {
    /// The call's channel.
    room: Option<String>,
    microphone: Part,
    camera: Part,
    stream: Part,
}

impl Paused {
    fn any(&self) -> bool {
        self.microphone.ours() || self.camera.ours() || self.stream.ours()
    }
}

/// Lets go of what was turned on by hand since, and of everything as the
/// call ends. In another channel the camera and the stream aren't those
/// turned off; the microphone is.
pub fn follow(app: &mut App) {
    let Some(mut paused) = app.call.paused_all.take() else {
        return;
    };
    let voice = &app.client.state().voice;
    if !voice.active() {
        return;
    }
    if paused.room != voice.room {
        paused.room.clone_from(&voice.room);
        (paused.camera, paused.stream) = (Part::Left, Part::Left);
    }
    paused.microphone.follow(voice.muted);
    paused.camera.follow(voice.camera_phase == CameraPhase::Off);
    match &voice.sharing {
        Some(sharing) => paused.stream.follow(sharing.showing.paused),
        None => paused.stream = Part::Left,
    }
    app.call.paused_all = paused.any().then_some(paused);
}

/// The keybind, or the dock's button, pressed.
pub fn press(app: &mut App) -> Task<Message> {
    follow(app);
    match app.call.paused_all.take() {
        Some(paused) => undo(app, &paused),
        None => pause(app),
    }
}

fn pause(app: &mut App) -> Task<Message> {
    // One about to go on doesn't.
    super::camera_preview::close(app);
    let voice = &app.client.state().voice;
    if !voice.active() {
        return Task::none();
    }
    // While the call connects, its microphone is as it will start.
    let joining = voice.phase == Phase::Joining;
    let talks = if joining {
        let (unmuted, deafened) = crate::account::joins(app);
        unmuted && !deafened
    } else {
        !voice.muted
    };
    let films = voice.camera_phase != CameraPhase::Off;
    let streams = voice
        .sharing
        .as_ref()
        .is_some_and(|sharing| !sharing.showing.paused);
    let paused = Paused {
        room: voice.room.clone(),
        microphone: Part::told(talks),
        camera: Part::told(films),
        stream: Part::told(streams),
    };
    if !paused.any() {
        return Task::none();
    }
    app.call.paused_all = Some(paused);
    if talks && joining {
        super::toggle_on_join_quietly(app, false);
    } else if talks {
        app.client.dispatch(Action::MuteQuietly(true));
    }
    if films {
        app.client.dispatch(Action::Voice(Command::Video(false)));
    }
    if streams {
        return super::on_air::update(app, super::on_air::Event::Pause(true));
    }
    app.sync()
}

fn undo(app: &mut App, paused: &Paused) -> Task<Message> {
    let voice = &app.client.state().voice;
    // Unmuting would undeafen who has deafened since.
    if paused.microphone.ours() && !voice.deafened {
        if voice.phase == Phase::Joining {
            // Unless unmuted by hand meanwhile.
            if !crate::account::joins(app).0 {
                super::toggle_on_join_quietly(app, false);
            }
        } else {
            super::explain_server(app);
            app.client.dispatch(Action::MuteQuietly(false));
        }
    }
    // It was on in this same call: its preview doesn't ask first.
    if paused.camera.ours() {
        app.client.dispatch(Action::Voice(Command::Video(true)));
    }
    if paused.stream.ours() {
        return super::on_air::update(app, super::on_air::Event::Pause(false));
    }
    app.sync()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_turned_on_by_hand_is_no_longer_ours() {
        let mut part = Part::told(true);
        part.follow(false);
        assert!(part.ours(), "the call hasn't taken it yet");
        part.follow(true);
        assert_eq!(part, Part::Off);
        part.follow(false);
        assert_eq!(part, Part::Left);
        part.follow(true);
        assert_eq!(part, Part::Left, "off again by hand, it stays theirs");
        assert!(!Part::told(false).ours(), "off before, it's left");
    }
}
