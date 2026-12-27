//! The sound maker, under a sound of Notifications: a small grid of notes,
//! or up to five seconds of the microphone cut to size
//! (`backcord_core::sound_maker`). What's saved plays for that sound as a
//! file chosen does, in the preset playing or in a new one. The microphone
//! is open only between Record and Stop, and nothing goes on once the maker
//! closes, as it does with its page.

use backcord_core::{
    sound_maker::{
        self as maker, LONGEST_STEP, Notes, PITCHES, SHORTEST_STEP, STEPS, State, Take, Timbre,
    },
    sounds::Sound,
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, mouse_area, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action, slider},
    ctx::Cx,
    form::{self, switch},
    layout::ChosenSound,
    settings::{Event as SettingsEvent, Page, Settings},
    style,
    widgets::press::{Role, press},
};

/// A cell of the grid, and the space round it.
const CELL: iced::Size = iced::Size::new(32.0, 16.0);
const BETWEEN: f32 = 3.0;
/// The bars a recording's shape is drawn in, and how tall the loudest is.
const BARS: usize = 60;
const TALLEST: f32 = 40.0;
/// The trim's sliders go by hundredths of a second.
const TICK: usize = 10;
/// The timbres' names, in `Timbre::ALL`'s order.
const TIMBRES: [&str; 4] = ["Soft", "Bell", "Pluck", "Game"];

/// A sound being made.
#[derive(Default)]
pub struct Maker {
    /// The sound it's for, by its place in `Sound::ALL`.
    pub index: usize,
    pub notes: Notes,
    /// From the microphone, rather than from the grid.
    records: bool,
    take: Option<Take>,
    /// Its state as last shown: once it isn't recording, no beat is needed.
    shown: Option<State>,
    /// The piece kept, in [`TICK`]s; no end is the recording's own.
    from: u32,
    to: Option<u32>,
    fade: bool,
    saving: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The maker opened for a sound, or closed if it's that one's.
    Open(usize),
    Close,
    /// The microphone, or the grid.
    Records(bool),
    /// A step's note, or none.
    Note(usize, Option<u8>),
    /// How long a step lasts, in ms.
    Step(u16),
    Timbre(usize),
    Clear,
    Record,
    Stop,
    /// A beat while it records.
    Beat,
    From(u32),
    To(u32),
    Fade(bool),
    Play,
    Save,
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::SoundMaker(event))
}

/// A beat while a sound is recorded: its shape grows, and it stops by
/// itself.
pub fn beat() -> Message {
    message(Event::Beat)
}

impl Maker {
    /// Whether what's shown of the recording is still to change by itself.
    pub fn recording(&self) -> bool {
        self.take.is_some() && self.shown == Some(State::Recording)
    }

    /// The recording's length, in [`TICK`]s.
    fn length(&self) -> u32 {
        self.take
            .as_ref()
            .map_or(0, |take| (take.length_ms() / TICK) as u32)
    }

    fn ready(&self) -> bool {
        self.take
            .as_ref()
            .is_some_and(|take| take.state() == State::Ready)
    }

    /// Whether there's a sound to play or save.
    fn made(&self) -> bool {
        if self.records {
            self.ready()
        } else {
            !self.notes.is_empty()
        }
    }

    /// The sound as it's played and saved.
    fn sound(&self) -> Vec<f32> {
        if !self.records {
            return self.notes.sound();
        }
        let Some(take) = self.take.as_ref().filter(|_| self.ready()) else {
            return Vec::new();
        };
        let to = self.to.unwrap_or_else(|| self.length());
        maker::cut(
            &take.sound(),
            self.from as usize * TICK,
            to as usize * TICK,
            self.fade,
        )
    }

    /// The recording goes, and its microphone with it.
    fn forget(&mut self) {
        self.take = None;
        self.shown = None;
        self.from = 0;
        self.to = None;
    }
}

impl Settings {
    pub(in crate::settings) fn maker_event(
        &mut self,
        event: Event,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        cx.touch();
        if let Event::Open(index) = event {
            self.sound_note = None;
            self.sound_maker = (index < Sound::ALL.len()
                && self
                    .sound_maker
                    .as_ref()
                    .is_none_or(|maker| maker.index != index))
            .then(|| opened(index, cx));
            return Task::none();
        }
        let Some(maker) = &mut self.sound_maker else {
            return Task::none();
        };
        match event {
            Event::Open(_) => {}
            Event::Close => self.sound_maker = None,
            Event::Records(records) => {
                if let Some(take) = &maker.take {
                    take.stop();
                }
                maker.shown = maker.take.as_ref().map(Take::state);
                maker.records = records;
            }
            Event::Note(step, pitch) => {
                if let Some(at) = maker.notes.steps.get_mut(step) {
                    *at = pitch.filter(|pitch| usize::from(*pitch) < PITCHES.len());
                }
            }
            Event::Step(ms) => maker.notes.step_ms = ms.clamp(SHORTEST_STEP, LONGEST_STEP),
            Event::Timbre(index) => {
                maker.notes.timbre = Timbre::ALL.get(index).copied().unwrap_or_default();
            }
            Event::Clear => maker.notes.steps = [None; STEPS],
            Event::Record => {
                if cx.state().voice.active() || maker.recording() {
                    return Task::none();
                }
                if let Some(why) = backcord_core::hardening::mic_refusal(false) {
                    cx.client.app.state.notice = Some(tr(why).to_owned());
                    return Task::none();
                }
                self.sound_note = None;
                maker.forget();
                let take = Take::record(cx.state().voice.microphone.clone());
                maker.shown = Some(take.state());
                maker.take = Some(take);
            }
            Event::Stop => {
                if let Some(take) = &maker.take {
                    take.stop();
                    maker.shown = Some(take.state());
                }
            }
            Event::Beat => maker.shown = maker.take.as_ref().map(Take::state),
            Event::From(from) => {
                let to = maker.to.unwrap_or_else(|| maker.length());
                maker.from = from.min(to.saturating_sub(shortest()));
            }
            Event::To(to) => {
                let length = maker.length();
                let to = to.max(maker.from + shortest()).min(length);
                maker.to = (to < length).then_some(to);
            }
            Event::Fade(on) => maker.fade = on,
            Event::Play => {
                if !maker.made() {
                    return Task::none();
                }
                let sound = maker.sound();
                let gain = Sound::ALL
                    .get(maker.index)
                    .map_or(0.0, |sound| cx.layout.voice.sound_gain(*sound));
                maker::play(&sound, gain, cx.state().voice.speaker.as_deref());
            }
            Event::Save => {
                if !maker.made() || maker.saving {
                    return Task::none();
                }
                let sound = maker.sound();
                if maker::silent(&sound) {
                    self.sound_note = Some(
                        tr("There's nothing to hear in this recording: record it again.")
                            .to_owned(),
                    );
                    return Task::none();
                }
                maker.saving = true;
                let made = (!maker.records).then(|| maker.notes.clone());
                let (index, root) = (maker.index, cx.client.root().to_owned());
                let voice = &cx.layout.voice;
                let into = voice
                    .sound_preset
                    .zip(voice.preset())
                    .map(|(at, preset)| (at, preset.name.clone()));
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || keep_made(&root, &sound, made))
                            .await
                            .unwrap_or_else(|error| Err(error.to_string()))
                    },
                    move |made| Message::Settings(SettingsEvent::SoundMade(index, into, made)),
                );
            }
        }
        Task::none()
    }

    /// What was made for the sound at `index` was kept, and its maker
    /// closes; or it wasn't, and it can be saved again.
    pub(in crate::settings) fn maker_saved(&mut self, index: usize, kept: bool) {
        if let Some(maker) = &mut self.sound_maker
            && maker.index == index
            && maker.saving
        {
            maker.saving = false;
            if kept {
                self.sound_maker = None;
            }
        }
    }

    /// A recording going on goes as a call begins, or as Hardening stops
    /// allowing the microphone; one that's done stays.
    pub(in crate::settings) fn maker_sync(&mut self, cx: &mut Cx<'_>) {
        let Some(maker) = self.sound_maker.as_mut().filter(|maker| maker.recording()) else {
            return;
        };
        let active = cx.state().voice.active();
        if active || backcord_core::hardening::mic_refusal(active).is_some() {
            maker.forget();
            cx.touch();
        }
    }

    /// App Lock shut: the microphone doesn't go on under it.
    pub(in crate::settings) fn maker_rest(&mut self) {
        if let Some(maker) = self.sound_maker.as_mut().filter(|maker| maker.recording()) {
            maker.forget();
        }
    }
}

/// The least a recording's piece lasts, in [`TICK`]s.
fn shortest() -> u32 {
    (maker::SHORTEST_MS / TICK) as u32
}

/// The maker for the sound at `index`, with the notes of the one made for
/// it, if it was.
fn opened(index: usize, cx: &Cx<'_>) -> Maker {
    let voice = &cx.layout.voice;
    let notes = voice
        .preset()
        .zip(Sound::ALL.get(index))
        .and_then(|(preset, sound)| preset.files.get(sound)?.made.clone())
        .unwrap_or_default()
        .tidied();
    Maker {
        index,
        notes,
        fade: true,
        ..Maker::default()
    }
}

/// Writes `sound` in the data folder `root`'s sounds, with the grid it was
/// `made` on. Off the window's thread: it encodes the sound.
pub fn keep_made(
    root: &std::path::Path,
    sound: &[f32],
    made: Option<Notes>,
) -> Result<ChosenSound, String> {
    let data = maker::encode(sound).map_err(|error| error.to_string())?;
    let file = super::keep_sound(root, &data, "ogg")?;
    let name = tr(if made.is_some() {
        "My notes"
    } else {
        "My recording"
    });
    Ok(ChosenSound {
        file,
        name: name.to_owned(),
        made,
    })
}

impl<'a> Page<'a> {
    /// The maker, under the row of the sound it's for.
    pub(super) fn sound_maker(self, maker: &'a Maker) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ways = [tr("Notes"), tr("Record")];
        let mut parts = vec![crate::controls::choices(
            theme,
            &ways,
            usize::from(maker.records),
            |index| message(Event::Records(index == 1)),
        )];
        if maker.records {
            self.maker_take(maker, &mut parts);
        } else {
            self.maker_grid(maker, &mut parts);
        }
        let made = maker.made();
        let button = |label: &'static str, kind, event: Option<Event>| -> Element<'a, Message> {
            action(theme, tr(label), kind, event.map(message))
                .small()
                .into()
        };
        parts.push(form::buttons([
            button("Play", Kind::Plain, made.then_some(Event::Play)),
            button(
                "Save",
                Kind::Primary,
                (made && !maker.saving).then_some(Event::Save),
            ),
            button("Close", Kind::Ghost, Some(Event::Close)),
        ]));
        // In from the row it belongs to.
        container(form::group(parts))
            .padding(iced::Padding {
                top: 8.0,
                right: 0.0,
                bottom: 12.0,
                left: 44.0,
            })
            .width(Length::Fill)
            .into()
    }

    /// The grid of notes, the highest at the top, with their timbre and
    /// their pace.
    fn maker_grid(self, maker: &'a Maker, parts: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let notes = &maker.notes;
        parts.push(form::note(
            theme,
            tr("Click a square to put a note there, from left to right. An empty step lets the note before it ring."),
        ));
        let steps = notes.steps.iter().enumerate().map(|(step, chosen)| {
            let cells = (0..PITCHES.len() as u8).rev().map(|pitch| {
                let on = *chosen == Some(pitch);
                let color = if on { theme.accent } else { theme.active };
                mouse_area(
                    container(iced::widget::Space::new())
                        .width(CELL.width)
                        .height(CELL.height)
                        .style(move |_| style::rounded(color, 4.0)),
                )
                .interaction(iced::mouse::Interaction::Pointer)
                .on_press(message(Event::Note(step, (!on).then_some(pitch))))
                .into()
            });
            let said = chosen
                .and_then(|pitch| PITCHES.get(usize::from(pitch)).copied())
                .unwrap_or_else(|| tr("no note"));
            let lower = chosen.map(|pitch| Event::Note(step, pitch.checked_sub(1)));
            let higher = match chosen {
                None => Some(0),
                Some(pitch) => Some(pitch + 1).filter(|up| usize::from(*up) < PITCHES.len()),
            }
            .map(|pitch| Event::Note(step, Some(pitch)));
            press(
                tf("Step {}: {}", &[(step + 1).to_string(), said.to_owned()]),
                Role::Slider,
                theme.text,
                None,
            )
            .choices(lower.map(message), higher.map(message))
            .round(5.0, 2.0)
            .wrap(column(cells).spacing(BETWEEN))
        });
        parts.push(row(steps).spacing(BETWEEN).into());
        let timbre = Timbre::ALL
            .iter()
            .position(|timbre| *timbre == notes.timbre)
            .unwrap_or(0);
        parts.push(crate::controls::choices(
            theme,
            &TIMBRES.map(tr),
            timbre,
            |index| message(Event::Timbre(index)),
        ));
        // By tens of ms.
        let shortest = u32::from(SHORTEST_STEP) / 10;
        let now = u32::from(notes.step_ms) / 10;
        parts.push(
            slider(
                tr("Length of a step"),
                now.saturating_sub(shortest),
                u32::from(LONGEST_STEP) / 10 - shortest,
                move |value| message(Event::Step(((value + shortest) * 10) as u16)),
            )
            .step(1)
            .shown(format!("{} ms", notes.step_ms))
            .view(theme),
        );
        parts.push(form::buttons([action(
            theme,
            tr("Clear"),
            Kind::Ghost,
            (!notes.is_empty()).then(|| message(Event::Clear)),
        )
        .small()
        .into()]));
    }

    /// The recording: its button, its shape with the piece kept lit, and
    /// that piece's ends.
    fn maker_take(self, maker: &'a Maker, parts: &mut Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let in_call = self.cx.state.voice.active();
        let recording = maker.recording();
        let state = maker.take.as_ref().map(Take::state);
        parts.push(form::note(
            theme,
            tr("Records up to 5 seconds of your microphone, from Record to Stop. It stays in memory alone until you save it."),
        ));
        let (label, event) = if recording {
            ("Stop", Some(Event::Stop))
        } else if state == Some(State::Ready) {
            ("Record again", Some(Event::Record))
        } else {
            ("Record", Some(Event::Record))
        };
        let seconds = |ticks: u32| format!("{:.2} s", ticks as f32 * TICK as f32 / 1000.0);
        let mut buttons: Vec<Element<'a, Message>> = vec![
            action(
                theme,
                tr(label),
                Kind::Plain,
                event.filter(|_| recording || !in_call).map(message),
            )
            .small()
            .into(),
        ];
        let length = maker.length();
        if length > 0 {
            buttons.push(text(seconds(length)).size(14).color(theme.muted).into());
        }
        parts.push(form::buttons(buttons));
        let trouble = match state {
            _ if in_call => Some(tr("You're in a call: this works outside one.")),
            Some(State::Failed) => Some(tr("BACKCORD can't read this microphone.")),
            _ => None,
        };
        parts.extend(trouble.map(|said| form::note_in(said, theme.text)));
        let Some(take) = maker.take.as_ref().filter(|_| length > 0) else {
            return;
        };
        // While it records, the bars fill from the left.
        let whole = if recording {
            (maker::LONGEST_MS / TICK) as u32
        } else {
            length
        };
        let filled = (BARS * length as usize)
            .div_ceil(whole.max(1) as usize)
            .clamp(1, BARS);
        let mut peaks = take.shape(filled);
        peaks.resize(BARS, 0.0);
        let to = maker.to.unwrap_or(length);
        let bars = peaks.into_iter().enumerate().map(|(at, peak)| {
            let tick = at as u32 * whole / BARS as u32;
            let kept = recording || (maker.from..to).contains(&tick);
            let color = if kept { theme.accent } else { theme.active };
            container(iced::widget::Space::new())
                .width(Length::Fill)
                .height((peak * TALLEST).max(2.0))
                .style(move |_| style::rounded(color, 1.0))
                .into()
        });
        parts.push(
            row(bars)
                .spacing(2)
                .height(TALLEST)
                .align_y(Alignment::Center)
                .into(),
        );
        if recording {
            return;
        }
        let end = |label, value, event: fn(u32) -> Event| {
            slider(tr(label), value, length, move |value| message(event(value)))
                .step(1)
                .mark(false)
                .shown(seconds(value))
                .view(theme)
        };
        parts.push(end("Begins at", maker.from, Event::From));
        parts.push(end("Ends at", to, Event::To));
        parts.push(
            switch(
                tr("Fade in and out"),
                maker.fade,
                Some(message(Event::Fade(!maker.fade))),
            )
            .view(self.cx.look),
        );
    }
}
