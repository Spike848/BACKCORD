//! What's wrong with the call's microphone, said in the dock as Discord's
//! notices: it has given nothing for a while (muted or at zero volume in
//! Windows, its own switch on, or no input at all), with the way to put it
//! right, the microphone or the speakers chosen went away and the default
//! ones stand in, or DeepFilterNet is too much for this computer, with RNNoise
//! instead; and, where chosen in Voice & video, the voice sent keeps
//! distorting. Never a sound. Dismiss puts one away for the rest of the call, unless
//! something else goes wrong. The call's microphone finds both out
//! (`backcord_core::discord_audio::Capture`).

use std::borrow::Cow;

use backcord_core::{
    noise::Suppressor,
    voice::{Silence, State},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{column, text},
};

use super::Event as CallEvent;
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    form,
};

/// What the dock says of the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Silent(Silence),
    /// The microphone, or the speakers, chosen went away, and the default
    /// ones stand in.
    Away {
        microphone: bool,
        speakers: bool,
    },
    /// DeepFilterNet keeps falling behind.
    Struggling,
    /// The voice sent keeps reaching full scale, and distorts.
    Clipping,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Windows' sound settings, where the microphone is muted.
    SoundSettings,
    /// The one shown put away.
    Dismiss,
}

/// The notice to show: none while the microphone works, or once this one
/// was put away.
pub fn shown(voice: &State, dismissed: Option<Notice>) -> Option<Notice> {
    let notice = match voice.silence {
        Some(why) if !voice.muted => Notice::Silent(why),
        _ if voice.microphone_away || voice.speakers_away => Notice::Away {
            microphone: voice.microphone_away,
            speakers: voice.speakers_away,
        },
        _ if voice.struggling => Notice::Struggling,
        _ if voice.clipping && !voice.muted => Notice::Clipping,
        _ => return None,
    };
    (voice.active() && dismissed != Some(notice)).then_some(notice)
}

/// Another call starts with nothing put away.
pub fn follow(app: &mut App) {
    if !app.client.state().voice.active() {
        app.call.microphone_dismissed = None;
    }
}

pub fn update(app: &mut App, event: &Event) {
    match event {
        Event::SoundSettings => crate::browser::open_sound_settings(),
        Event::Dismiss => {
            let shown = shown(&app.client.state().voice, app.call.microphone_dismissed);
            if shown.is_some() {
                app.call.microphone_dismissed = shown;
            }
        }
    }
}

/// Why the microphone, by its name, gives nothing, in Discord's words, and
/// what to do about it where there's more to say.
pub fn silence_words(why: Silence, microphone: &str) -> (Cow<'static, str>, &'static str) {
    match why {
        Silence::SystemMuted => (
            tr(
                "Well, it looks like your input device is muted in Windows settings. Let's fix that!",
            )
            .into(),
            "",
        ),
        Silence::SystemZeroVolume => (
            tr(
                "Well, it looks like your input device's volume is set to zero in Windows settings. Let's fix that!",
            )
            .into(),
            "",
        ),
        Silence::HardwareMute if !microphone.is_empty() => (
            t(format!(
                "Well, it looks like the {microphone} microphone hardware mute switch is on."
            ))
            .into(),
            "",
        ),
        Silence::HardwareMute | Silence::NoInput => (
            tr("BACKCORD isn't detecting any input from your mic.").into(),
            tr("Please check that you've selected the right input device."),
        ),
    }
}

/// The notice, while there's one, with what puts it right and Dismiss.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let voice = &ctx.state.voice;
    let notice = shown(voice, ctx.call.microphone_dismissed)?;
    let theme = ctx.look.theme;
    let send = |event| Message::Call(CallEvent::Microphone(event));
    let (said, advice, fix) = match notice {
        Notice::Silent(why) => {
            let (said, advice) = silence_words(why, crate::settings::voice::microphone_name(voice));
            let fix = matches!(why, Silence::SystemMuted | Silence::SystemZeroVolume)
                .then(|| (tr("Visit Windows settings"), send(Event::SoundSettings)));
            (said, advice, fix)
        }
        Notice::Away {
            microphone,
            speakers,
        } => (
            tr(match (microphone, speakers) {
                (true, true) => {
                    "Your microphone and speakers went away: the default ones are used until they're back."
                }
                (true, false) => {
                    "Your microphone went away: the default one is used until it's back."
                }
                _ => "Your speakers went away: the default ones are used until they're back.",
            })
            .into(),
            "",
            None,
        ),
        Notice::Struggling => (
            tr("This computer is too busy for DeepFilterNet, so some noise gets through.").into(),
            tr("RNNoise is lighter: it takes out steady noise, though less of your typing."),
            Some((
                tr("Use RNNoise"),
                Message::Call(CallEvent::Suppressor(Suppressor::RNNoise)),
            )),
        ),
        Notice::Clipping => (
            tr("Your voice is too loud, and distorts.").into(),
            tr("Turn your microphone down, here or in Windows, or speak a little further from it."),
            Some((tr("Visit Windows settings"), send(Event::SoundSettings))),
        ),
    };
    let mut body = column![text(said).size(14).color(theme.text)].spacing(4);
    if !advice.is_empty() {
        body = body.push(text(advice).size(12).color(theme.secondary));
    }
    let fix = fix.map(|(label, message)| {
        action(theme, label, Kind::Plain, Some(message))
            .small()
            .into()
    });
    let dismiss = action(
        theme,
        tr("Dismiss"),
        Kind::Ghost,
        Some(send(Event::Dismiss)),
    )
    .small()
    .into();
    body = body.push(form::buttons(fix.into_iter().chain([dismiss])));
    Some(body.into())
}
