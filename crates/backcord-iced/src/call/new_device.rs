//! Discord Phoenix's suggestion of an audio device plugged in: as a headset
//! or a microphone is connected while BACKCORD runs, the account's card
//! asks "Switch audio to X?" with Switch Input + Output, Switch Input or
//! Switch Output, as fits what was plugged in; "Don't suggest X again"
//! never offers it again on this device, and the cross puts it away.
//!
//! The core lists the system's devices as they change
//! ([`backcord_core::watch_devices`]), by the ids calls choose them by. The
//! first listing is what was there at the start; a device is offered when
//! a later one finds it new, unless it's the one already chosen or one not
//! to suggest. A headset's microphone and speakers come as one, by the
//! sound card they share.
//!
//! With an order of devices given in Voice & video, nothing is asked for its
//! microphones, or its speakers: as one comes or goes, and as BACKCORD
//! starts, the first of the order that's present is taken ([`best`]). One
//! chosen by hand stays until then, and so does the one in use where none of
//! the order is present.

use std::collections::BTreeSet;

use backcord_core::{Endpoint, Endpoints, application::Action, voice::Command};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{button, column, container, rich_text, row, span, text, tooltip},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind},
    fonts::{BOLD, SEMIBOLD},
    layout::RankedDevice,
    pictures::Icon,
};

/// The devices seen, and those offered.
#[derive(Default)]
pub struct NewDevices {
    /// The microphones' and the speakers' ids as last listed; none before
    /// the first listing.
    seen: Option<(Vec<String>, Vec<String>)>,
    /// The devices as last listed, for [`super::headset_notice`].
    pub found: Endpoints,
    /// The devices offered, the newest last, and the one shown.
    pub offered: Vec<Offer>,
    pub picked: usize,
}

/// A device offered: a microphone, speakers, or a headset's both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub name: String,
    pub microphone: Option<String>,
    pub speakers: Option<String>,
}

impl Offer {
    fn ids(&self) -> impl Iterator<Item = &String> {
        self.microphone.iter().chain(&self.speakers)
    }
}

/// What's done on the suggestion.
#[derive(Clone, Debug)]
pub enum Event {
    /// The system's devices as listed now.
    Listed(Endpoints),
    /// Another of several offered shown.
    Pick(usize),
    /// Switch to the one shown: its microphone, its speakers, or both.
    Switch { input: bool, output: bool },
    /// Don't suggest it again.
    Ignore,
    /// The cross: every offer goes.
    Dismiss,
}

impl NewDevices {
    /// Takes the devices listed now: offers those that weren't listed
    /// before, unless chosen already (`chosen`, the microphone's and the
    /// speakers' ids) or `ignored`, and lets go of offers whose device
    /// went. The first listing offers nothing. Says whether it was a
    /// change after the first.
    pub fn listed(
        &mut self,
        found: &Endpoints,
        chosen: (Option<&str>, Option<&str>),
        ignored: &BTreeSet<String>,
    ) -> bool {
        let ids = |list: &[Endpoint]| list.iter().map(|device| device.id.clone()).collect();
        let Some((microphones, speakers)) = self
            .seen
            .replace((ids(&found.microphones), ids(&found.speakers)))
        else {
            return false;
        };
        let here = |id: &Option<String>, list: &[Endpoint]| {
            id.as_ref()
                .is_none_or(|id| list.iter().any(|device| &device.id == id))
        };
        let shown = self.shown().cloned();
        self.offered.retain(|offer| {
            here(&offer.microphone, &found.microphones) && here(&offer.speakers, &found.speakers)
        });
        // The one shown stays so, whichever went before it.
        if let Some(at) = self
            .offered
            .iter()
            .position(|offer| Some(offer) == shown.as_ref())
        {
            self.picked = at;
        }
        fn new<'a>(
            list: &'a [Endpoint],
            before: &[String],
            chosen: Option<&str>,
            ignored: &BTreeSet<String>,
        ) -> Vec<&'a Endpoint> {
            list.iter()
                .filter(|device| {
                    !before.contains(&device.id)
                        && !ignored.contains(&device.id)
                        && chosen != Some(device.id.as_str())
                })
                .collect()
        }
        let offers = pair(
            &new(&found.microphones, &microphones, chosen.0, ignored),
            &new(&found.speakers, &speakers, chosen.1, ignored),
        );
        if !offers.is_empty() {
            self.picked = self.offered.len();
            self.offered.extend(offers);
        }
        self.picked = self.picked.min(self.offered.len().saturating_sub(1));
        true
    }

    /// Lets go of what's offered of the kinds that have an order of their
    /// own.
    fn ordered(&mut self, microphones: bool, speakers: bool) {
        for offer in &mut self.offered {
            offer.microphone.take_if(|_| microphones);
            offer.speakers.take_if(|_| speakers);
        }
        self.offered.retain(|offer| offer.ids().next().is_some());
        self.picked = self.picked.min(self.offered.len().saturating_sub(1));
    }

    /// The offer shown.
    pub fn shown(&self) -> Option<&Offer> {
        self.offered.get(self.picked)
    }

    /// The offer shown goes, the one after it showing.
    fn answered(&mut self) -> Option<Offer> {
        (self.picked < self.offered.len()).then(|| {
            let offer = self.offered.remove(self.picked);
            self.picked = self.picked.min(self.offered.len().saturating_sub(1));
            offer
        })
    }
}

/// The first of `order` that's present: by its id, or by its name where
/// the system gave it another one, as another port does.
fn best<'a>(order: &[RankedDevice], present: &'a [Endpoint]) -> Option<&'a Endpoint> {
    order.iter().find_map(|ranked| {
        present
            .iter()
            .find(|device| device.id == ranked.id)
            .or_else(|| present.iter().find(|device| device.name == ranked.name))
    })
}

/// The device of `order` to switch to, now that `present` are there and
/// `before` were (none before the first listing): none while the same ones
/// are, or when it's the one `chosen`.
fn taken(
    order: &[RankedDevice],
    present: &[Endpoint],
    before: Option<&[String]>,
    chosen: Option<&str>,
) -> Option<String> {
    let same = before.is_some_and(|before| {
        before.len() == present.len() && present.iter().all(|device| before.contains(&device.id))
    });
    if same {
        return None;
    }
    let id = &best(order, present)?.id;
    (chosen != Some(id.as_str())).then(|| id.clone())
}

/// The new devices as offers: a microphone and speakers on the same sound
/// card as one, a lone pair whose cards aren't known too, the rest each
/// alone.
fn pair(microphones: &[&Endpoint], speakers: &[&Endpoint]) -> Vec<Offer> {
    let lone = microphones.len() == 1 && speakers.len() == 1;
    let mut microphones: Vec<Option<&Endpoint>> = microphones.iter().copied().map(Some).collect();
    let mut offers = Vec::new();
    for speaker in speakers {
        let mate = microphones
            .iter_mut()
            .find(|microphone| {
                microphone.is_some_and(|microphone| match (&microphone.card, &speaker.card) {
                    (Some(one), Some(other)) => one == other,
                    _ => lone,
                })
            })
            .and_then(Option::take);
        offers.push(Offer {
            name: mate.map_or_else(|| speaker.name.clone(), |mate| shared_name(mate, speaker)),
            microphone: mate.map(|mate| mate.id.clone()),
            speakers: Some(speaker.id.clone()),
        });
    }
    offers.extend(microphones.into_iter().flatten().map(|microphone| Offer {
        name: microphone.name.clone(),
        microphone: Some(microphone.id.clone()),
        speakers: None,
    }));
    offers
}

/// A headset's name, from its microphone and speakers: the hardware's own
/// where the system says it, else the words both their names start with
/// ("Arctis 7" of "Arctis 7 Analog Stereo" and "Arctis 7 Mono"), else the
/// speakers'.
fn shared_name(microphone: &Endpoint, speakers: &Endpoint) -> String {
    if let Some(hardware) = speakers.hardware.as_ref().or(microphone.hardware.as_ref()) {
        return hardware.clone();
    }
    let words: Vec<&str> = microphone
        .name
        .split_whitespace()
        .zip(speakers.name.split_whitespace())
        .take_while(|(one, other)| one == other)
        .map(|(word, _)| word)
        .collect();
    if words.is_empty() {
        speakers.name.clone()
    } else {
        words.join(" ")
    }
}

/// The system's devices as they change, while the window runs.
pub fn subscription() -> iced::Subscription<Message> {
    iced::Subscription::run(listings)
        .map(|found| Message::Call(super::Event::NewDevice(Event::Listed(found))))
}

fn listings() -> impl iced::futures::Stream<Item = Endpoints> {
    let (send, listed) = iced::futures::channel::mpsc::unbounded();
    backcord_core::watch_devices(move |found| send.unbounded_send(found).is_ok());
    listed
}

pub fn update(app: &mut App, event: Event) {
    let devices = &mut app.call.new_devices;
    match event {
        Event::Listed(found) => {
            let voice = &app.client.state().voice;
            let chosen = (voice.microphone.as_deref(), voice.speaker.as_deref());
            let (microphones, speakers) = (
                &app.layout.voice.microphone_order,
                &app.layout.voice.speaker_order,
            );
            let before = devices.seen.clone();
            let changed = devices.listed(&found, chosen, &app.layout.ignored_devices);
            devices.ordered(!microphones.is_empty(), !speakers.is_empty());
            // A chat window opening finds what the main one chose.
            let (microphone, speaker) = if before.is_none() && crate::chatwin::is_child() {
                (None, None)
            } else {
                let before = before.as_ref();
                (
                    taken(
                        microphones,
                        &found.microphones,
                        before.map(|(microphones, _)| microphones.as_slice()),
                        chosen.0,
                    ),
                    taken(
                        speakers,
                        &found.speakers,
                        before.map(|(_, speakers)| speakers.as_slice()),
                        chosen.1,
                    ),
                )
            };
            // The device menus, once listed, list them again.
            if changed && !(voice.microphones.is_empty() && voice.speakers.is_empty()) {
                app.client.dispatch(Action::Voice(Command::Devices));
            }
            if let Some(id) = microphone {
                app.client.dispatch(Action::Voice(Command::Microphone(id)));
            }
            if let Some(id) = speaker {
                app.client.dispatch(Action::Voice(Command::Speaker(id)));
            }
            app.call.new_devices.found = found;
        }
        Event::Pick(index) => {
            if index < devices.offered.len() {
                devices.picked = index;
            }
        }
        Event::Switch { input, output } => {
            let Some(offer) = devices.answered() else {
                return;
            };
            if let Some(id) = offer.microphone.filter(|_| input) {
                app.client.dispatch(Action::Voice(Command::Microphone(id)));
            }
            if let Some(id) = offer.speakers.filter(|_| output) {
                app.client.dispatch(Action::Voice(Command::Speaker(id)));
            }
        }
        Event::Ignore => {
            let Some(offer) = devices.answered() else {
                return;
            };
            app.layout.ignored_devices.extend(offer.ids().cloned());
            crate::layout::store(
                app.client.root(),
                "ignored_devices",
                &app.layout.ignored_devices,
            );
        }
        Event::Dismiss => {
            devices.offered.clear();
            devices.picked = 0;
        }
    }
}

/// The suggestion at the top of the account's card, while there's one:
/// the question, with the device's name in bold, the switches, Don't
/// suggest again and the cross; several offered, Discord's "New audio
/// devices detected" over a button for each.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let devices = &ctx.call.new_devices;
    let offer = devices.shown()?;
    let theme = ctx.look.theme;
    let send = |event| Message::Call(super::Event::NewDevice(event));
    let (input, output) = (offer.microphone.is_some(), offer.speakers.is_some());
    let question = match (input, output) {
        (true, true) => backcord_iced_kit::i18n::tr("Switch audio to {}?"),
        (true, false) => backcord_iced_kit::i18n::tr("Switch audio input to {}?"),
        _ => backcord_iced_kit::i18n::tr("Switch audio output to {}?"),
    };
    let (before, after) = question.split_once("{}").unwrap_or((question, ""));
    let question = rich_text::<(), _, _, _>([
        span(before),
        span(offer.name.as_str()).font(BOLD),
        span(after),
    ])
    .size(14)
    .color(theme.text)
    .width(Length::Fill);
    let close = tooltip(
        button(container(ctx.look.glyph(Icon::X, 16, theme.secondary)).center(24))
            .padding(0)
            .on_press(send(Event::Dismiss))
            .style(controls::lit_style(None, theme.hover, 6.0))
            .by_keys(
                backcord_iced_kit::i18n::tr("Dismiss device suggestion"),
                theme.text,
            ),
        controls::tip(
            theme,
            backcord_iced_kit::i18n::tr("Dismiss device suggestion"),
        ),
        tooltip::Position::Top,
    )
    .gap(6);
    let mut panel = column![].spacing(8);
    if devices.offered.len() > 1 {
        panel = panel.push(
            row![
                text(backcord_iced_kit::i18n::tr("New audio devices detected"))
                    .size(12)
                    .font(SEMIBOLD)
                    .color(theme.secondary)
                    .width(Length::Fill),
                close,
            ]
            .align_y(Alignment::Center),
        );
        let mut picks = column![].spacing(2);
        for (index, other) in devices.offered.iter().enumerate() {
            let kind = if index == devices.picked {
                Kind::Plain
            } else {
                Kind::Ghost
            };
            picks = picks.push(
                controls::action(
                    theme,
                    other.name.as_str(),
                    kind,
                    Some(send(Event::Pick(index))),
                )
                .small(),
            );
        }
        panel = panel.push(picks).push(question);
    } else {
        panel = panel.push(
            row![
                ctx.look.glyph(Icon::Headphones, 16, theme.secondary),
                question,
                close
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    let switch = |label: &'static str, kind, input, output| {
        controls::action(
            theme,
            backcord_iced_kit::i18n::tr(label),
            kind,
            Some(send(Event::Switch { input, output })),
        )
        .small()
    };
    panel = panel.push(match (input, output) {
        (true, true) => Element::from(
            column![
                switch("Switch Input + Output", Kind::Primary, true, true).wide(28.0),
                row![
                    switch("Switch Input", Kind::Plain, true, false).wide(28.0),
                    switch("Switch Output", Kind::Plain, false, true).wide(28.0),
                ]
                .spacing(6),
            ]
            .spacing(6),
        ),
        (true, false) => switch("Switch Input", Kind::Primary, true, false)
            .wide(28.0)
            .into(),
        _ => switch("Switch Output", Kind::Primary, false, true)
            .wide(28.0)
            .into(),
    });
    panel = panel.push(
        controls::action(
            theme,
            backcord_iced_kit::i18n::t(format!("Don't suggest {} again", offer.name)),
            Kind::Ghost,
            Some(send(Event::Ignore)),
        )
        .small(),
    );
    Some(
        container(panel)
            .padding(Padding::from([10.0, 10.0]))
            .width(Length::Fill)
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, card: Option<&str>) -> Endpoint {
        Endpoint {
            id: id.into(),
            name: name.into(),
            card: card.map(str::to_owned),
            hardware: None,
            hands_free: false,
        }
    }

    fn listing(microphones: &[Endpoint], speakers: &[Endpoint]) -> Endpoints {
        Endpoints {
            microphones: microphones.to_vec(),
            speakers: speakers.to_vec(),
            default_microphone: None,
        }
    }

    /// Only devices plugged in after the first listing are offered; one
    /// already chosen or not to suggest isn't, and one unplugged goes.
    #[test]
    fn only_devices_plugged_in_later_are_offered() {
        let desk = device("desk", "Desk Mic", Some("1"));
        let speakers = device("speakers", "Speakers", Some("2"));
        let mic = device("arctis-mic", "Arctis 7 Mono", Some("5"));
        let phones = device("arctis-out", "Arctis 7 Analog Stereo", Some("5"));
        let none = BTreeSet::new();
        let mut devices = NewDevices::default();
        let start = listing(
            &[desk.clone(), mic.clone()],
            std::slice::from_ref(&speakers),
        );
        assert!(!devices.listed(&start, (None, None), &none));
        assert!(devices.offered.is_empty(), "what was there at the start");
        assert!(devices.listed(
            &listing(std::slice::from_ref(&desk), std::slice::from_ref(&speakers)),
            (None, None),
            &none
        ));
        assert!(devices.offered.is_empty(), "one unplugged isn't offered");
        let plugged = listing(&[desk.clone(), mic.clone()], &[speakers.clone(), phones]);
        devices.listed(&plugged, (None, None), &none);
        assert_eq!(
            devices.offered,
            [Offer {
                name: "Arctis 7".into(),
                microphone: Some("arctis-mic".into()),
                speakers: Some("arctis-out".into()),
            }],
            "the headset's microphone and speakers as one"
        );
        devices.listed(
            &listing(
                &[desk.clone(), mic.clone()],
                std::slice::from_ref(&speakers),
            ),
            (None, None),
            &none,
        );
        assert!(devices.offered.is_empty(), "unplugged, it goes");
        // One going before the one shown leaves that one showing.
        let [first, second, third] =
            ["First Mic", "Second Mic", "Third Mic"].map(|name| device(name, name, None));
        let all = listing(&[first, second.clone(), third.clone()], &[]);
        let mut devices = NewDevices::default();
        devices.listed(&listing(&[], &[]), (None, None), &none);
        devices.listed(&all, (None, None), &none);
        devices.picked = 1;
        let shown = devices.shown().cloned();
        assert!(shown.is_some());
        devices.listed(&listing(&[second, third], &[]), (None, None), &none);
        assert_eq!(devices.shown().cloned(), shown);
        let mut devices = NewDevices::default();
        devices.listed(
            &listing(std::slice::from_ref(&desk), &[]),
            (None, None),
            &none,
        );
        devices.listed(
            &listing(&[desk.clone(), mic.clone()], &[]),
            (Some("arctis-mic"), None),
            &none,
        );
        assert!(devices.offered.is_empty(), "already chosen");
        let ignored = BTreeSet::from(["usb".to_owned()]);
        devices.listed(
            &listing(&[desk, mic, device("usb", "USB Mic", None)], &[]),
            (None, None),
            &ignored,
        );
        assert!(devices.offered.is_empty(), "not to be suggested");
    }

    /// The first of the order that's present is taken as something comes or
    /// goes, by its name where its id is another; the same devices listed
    /// again leave the one chosen by hand.
    #[test]
    fn the_first_present_of_an_order_is_taken() {
        let ranked = |id: &str, name: &str| RankedDevice {
            id: id.into(),
            name: name.into(),
        };
        let order = [ranked("headset", "Headset"), ranked("desk", "Desk Mic")];
        let desk = device("desk", "Desk Mic", None);
        let headset = device("headset", "Headset", None);
        let other = device("other", "Other Mic", None);
        let alone = std::slice::from_ref(&desk);
        let both = [desk.clone(), headset];
        let ids = |list: &[Endpoint]| -> Vec<String> {
            list.iter().map(|device| device.id.clone()).collect()
        };
        assert_eq!(taken(&order, alone, None, None).as_deref(), Some("desk"));
        assert_eq!(
            taken(&order, &both, Some(&ids(alone)), Some("desk")).as_deref(),
            Some("headset"),
            "plugged in"
        );
        assert_eq!(
            taken(&order, alone, Some(&ids(&both)), Some("headset")).as_deref(),
            Some("desk"),
            "unplugged"
        );
        assert_eq!(
            taken(&order, &both, Some(&ids(&both)), Some("desk")),
            None,
            "nothing came or went"
        );
        assert_eq!(taken(&order, &both, None, Some("headset")), None);
        assert_eq!(taken(&order, &[other], None, Some("desk")), None);
        assert_eq!(taken(&[], &both, None, Some("desk")), None, "no order");
        let moved = device("headset-2", "Headset", None);
        assert_eq!(
            taken(&order, &[desk, moved], None, Some("desk")).as_deref(),
            Some("headset-2"),
            "in another port"
        );
    }

    /// Devices on different cards are offered each alone, the newest
    /// shown; answering one shows the next.
    #[test]
    fn devices_on_other_cards_come_alone() {
        let none = BTreeSet::new();
        let mut devices = NewDevices::default();
        devices.listed(&Endpoints::default(), (None, None), &none);
        devices.listed(
            &listing(
                &[device("usb", "USB Mic", Some("3"))],
                &[device("hdmi", "HDMI Monitor", Some("4"))],
            ),
            (None, None),
            &none,
        );
        let offered: Vec<_> = devices
            .offered
            .iter()
            .map(|offer| (offer.name.as_str(), offer.microphone.is_some()))
            .collect();
        assert_eq!(offered, [("HDMI Monitor", false), ("USB Mic", true)]);
        assert_eq!(devices.picked, 0);
        assert_eq!(
            devices.answered().map(|offer| offer.name),
            Some("HDMI Monitor".into())
        );
        assert_eq!(
            devices.shown().map(|offer| offer.name.as_str()),
            Some("USB Mic")
        );
    }

    #[test]
    fn a_headsets_name_is_its_hardwares_or_what_its_names_share() {
        let mut mic = device("m", "Microphone (Arctis 7 Chat)", None);
        let mut phones = device("p", "Headphones (Arctis 7 Game)", None);
        assert_eq!(shared_name(&mic, &phones), "Headphones (Arctis 7 Game)");
        mic.hardware = Some("Arctis 7".into());
        phones.hardware = Some("Arctis 7".into());
        assert_eq!(shared_name(&mic, &phones), "Arctis 7");
        let mic = device("m", "Jabra Evolve Mono", None);
        let phones = device("p", "Jabra Evolve Analog Stereo", None);
        assert_eq!(shared_name(&mic, &phones), "Jabra Evolve");
    }
}
