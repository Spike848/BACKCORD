//! The dock's word on a Bluetooth headset used as the call's microphone:
//! while it records, the system puts the whole headset in its hands-free
//! mode, and everything it plays drops to call quality. Said once for each
//! headset, from the moment its call is joined until answered or the call
//! ends, with the microphones to choose another from. Never a sound or a
//! pop-up. Which microphones are such headsets the core says as it lists the
//! system's devices ([`Endpoint::hands_free`]).

use backcord_core::{Endpoint, Endpoints};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element,
    widget::{column, text},
};

use super::{Event as CallEvent, Popup};
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    form,
};

/// The microphone a call opens: the one `chosen` while it's there, else the
/// system's default, or the only one.
fn in_use<'a>(found: &'a Endpoints, chosen: Option<&str>) -> Option<&'a Endpoint> {
    let there = |id: &str| found.microphones.iter().find(|device| device.id == id);
    chosen
        .and_then(there)
        .or_else(|| found.default_microphone.as_deref().and_then(there))
        .or(match found.microphones.as_slice() {
            [only] => Some(only),
            _ => None,
        })
}

/// Says it of the headset the call uses, unless it was said before; it goes
/// with the call, or as another microphone is chosen.
pub fn follow(app: &mut App) {
    let voice = &app.client.state().voice;
    if !voice.active() {
        app.call.headset = None;
        return;
    }
    let headset = in_use(&app.call.new_devices.found, voice.microphone.as_deref())
        .filter(|device| device.hands_free)
        .map(|device| device.id.clone());
    if app.call.headset != headset {
        app.call.headset = None;
    }
    if let Some(id) = headset
        && app.layout.headsets_told.insert(id.clone())
    {
        crate::layout::store(
            app.client.root(),
            "headsets_told",
            &app.layout.headsets_told,
        );
        app.call.headset = Some(id);
    }
}

/// The word, while there's one: with another microphone there, the menu to
/// choose it from, and Keep It, which puts it away.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    ctx.call.headset.as_ref()?;
    let theme = ctx.look.theme;
    let found = &ctx.call.new_devices.found;
    let another = found.microphones.iter().any(|device| !device.hands_free);
    let mut body = column![
        text(tr(
            "While its microphone is in use, a Bluetooth headset plays everything in call quality."
        ))
        .size(14)
        .color(theme.text)
    ]
    .spacing(4);
    if another {
        body = body.push(
            text(tr("With another microphone it keeps its full sound."))
                .size(12)
                .color(theme.secondary),
        );
    }
    let choose = another.then(|| {
        ctx.spot(
            action(
                theme,
                tr("Another Microphone"),
                Kind::Plain,
                Some(Message::Call(CallEvent::Open(Popup::Input))),
            )
            .small(),
        )
    });
    let keep = action(
        theme,
        tr("Keep It"),
        Kind::Ghost,
        Some(Message::Call(CallEvent::KeepHeadset)),
    )
    .small()
    .into();
    body = body.push(form::buttons(choose.into_iter().chain([keep])));
    Some(body.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_microphone_in_use_is_the_chosen_one_then_the_default() {
        let device = |id: &str| Endpoint {
            id: id.into(),
            name: id.into(),
            card: None,
            hardware: None,
            hands_free: false,
        };
        let mut found = Endpoints {
            microphones: vec![device("desk"), device("buds")],
            speakers: vec![],
            default_microphone: Some("buds".into()),
        };
        let used = |found: &Endpoints, chosen| in_use(found, chosen).map(|used| used.id.clone());
        assert_eq!(used(&found, Some("desk")).as_deref(), Some("desk"));
        assert_eq!(used(&found, Some("gone")).as_deref(), Some("buds"));
        assert_eq!(used(&found, None).as_deref(), Some("buds"));
        found.default_microphone = None;
        assert_eq!(used(&found, None), None, "which one isn't known");
        found.microphones.truncate(1);
        assert_eq!(used(&found, None).as_deref(), Some("desk"));
    }
}
