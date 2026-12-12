//! Parla con Loquendo's panel: Ctrl+Shift+L opens it over the window, or a
//! keybind's Toggle Speak with Loquendo from any app, and nothing else
//! does: no menu or button shows it. What's typed in it, on Enter or
//! Speak, Loquendo's Roberto says at its own speed into the call through
//! the microphone, gate or push to talk or not, and here too
//! ([`backcord_core::tts_mic`]); out of a call, or muted, only here. Those
//! typed while one is said wait their turn; Stop ends them. Up and Down
//! bring back what was said, kept in memory only; Escape closes it.

use std::time::{Duration, Instant};

use backcord_core::tts_mic::{self, Line, Voice};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    keyboard::{self, key},
    widget::{column, container, mouse_area, row, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind as Button},
    fonts::BOLD,
    pictures::Icon,
};

/// The panel, for the tests to find.
pub const PANEL: &str = "tts-panel";
/// Its field.
pub const FIELD: &str = "tts-panel-field";
const WIDTH: f32 = 440.0;
/// The most sentences Up brings back.
const HISTORY: usize = 50;
/// A keybind on the same keys as Ctrl+Shift+L toggles once, not twice.
const TWICE: Duration = Duration::from_millis(300);

/// The panel: open or not, what's typed, what was said, the one brought
/// back, and whether Loquendo can speak, as when it opened.
#[derive(Debug)]
pub struct Panel {
    pub open: bool,
    pub draft: String,
    pub history: Vec<String>,
    pub recalled: Option<usize>,
    pub voice: Voice,
    /// The voice's install was asked for.
    pub installing: bool,
    /// The last toggle, and whether a keybind did it.
    toggled: Option<(bool, Instant)>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            draft: String::new(),
            history: Vec::new(),
            recalled: None,
            voice: Voice::Elsewhere,
            installing: false,
            toggled: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Ctrl+Shift+L.
    Toggle,
    /// The keybind's Toggle Speak with Loquendo.
    Keybind,
    Close,
    Draft(String),
    Speak,
    Stop,
    /// Up (`true`, older) or Down.
    Recall(bool),
    Install,
    /// Draws again while it speaks.
    Tick,
}

/// Where what's said goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Into the call, and here.
    Call,
    /// In a call with the microphone off: here only.
    Muted,
    /// Out of a call: here only.
    Away,
}

/// Where what's said goes now: into a Discord call this account is
/// connected to, unless its microphone is off.
pub fn place(app: &App) -> Place {
    let voice = &app.client.state().voice;
    if voice.phase != backcord_core::voice::Phase::Connected {
        Place::Away
    } else if voice.muted {
        Place::Muted
    } else {
        Place::Call
    }
}

/// Whether a key pressed is Ctrl+Shift+L, where L is on the layout or
/// where it is on a US keyboard.
pub fn toggles(
    key: &keyboard::Key,
    physical: key::Physical,
    modifiers: keyboard::Modifiers,
) -> bool {
    modifiers.control()
        && modifiers.shift()
        && !modifiers.alt()
        && !modifiers.logo()
        && (matches!(key.as_ref(), keyboard::Key::Character("l" | "L"))
            || physical == key::Physical::Code(key::Code::KeyL))
}

fn message(event: Event) -> Message {
    Message::TtsPanel(event)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Toggle | Event::Keybind => {
            let keybind = matches!(event, Event::Keybind);
            let panel = &mut app.tts_panel;
            let now = Instant::now();
            if let Some((by_keybind, at)) = panel.toggled
                && by_keybind != keybind
                && now.duration_since(at) < TWICE
            {
                return Task::none();
            }
            panel.toggled = Some((keybind, now));
            if panel.open {
                close(app);
                return Task::none();
            }
            let opened = open(app);
            // From another app, the window comes to the front with it.
            if keybind {
                return Task::batch([app.open_window(), opened]);
            }
            opened
        }
        Event::Close => {
            close(app);
            Task::none()
        }
        Event::Draft(draft) => {
            app.tts_panel.draft = draft;
            app.tts_panel.recalled = None;
            Task::none()
        }
        Event::Speak => {
            let text = app.tts_panel.draft.trim().to_owned();
            if text.is_empty() || app.tts_panel.voice != Voice::Ready {
                return Task::none();
            }
            let into_call = place(app) == Place::Call;
            let speaker = app.client.state().voice.speaker.clone();
            let panel = &mut app.tts_panel;
            if panel.history.last() != Some(&text) {
                panel.history.push(text.clone());
            }
            if panel.history.len() > HISTORY {
                panel.history.remove(0);
            }
            panel.draft.clear();
            panel.recalled = None;
            tts_mic::say(Line {
                text,
                into_call,
                speaker,
            });
            Task::none()
        }
        Event::Stop => {
            tts_mic::stop();
            Task::none()
        }
        Event::Recall(older) => {
            let panel = &mut app.tts_panel;
            let last = panel.history.len().checked_sub(1);
            let at = match (panel.recalled, older) {
                (_, _) if last.is_none() => return Task::none(),
                (None, true) => last,
                // Down with nothing brought back keeps the draft.
                (None, false) => return Task::none(),
                (Some(at), true) => Some(at.saturating_sub(1)),
                (Some(at), false) => (Some(at) < last).then_some(at + 1),
            };
            panel.recalled = at;
            panel.draft = at
                .and_then(|at| panel.history.get(at))
                .cloned()
                .unwrap_or_default();
            iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(FIELD))
        }
        Event::Install => {
            app.tts_panel.installing = true;
            backcord_core::narrator::ensure_loquendo(app.client.root().to_path_buf(), true);
            Task::none()
        }
        Event::Tick => Task::none(),
    }
}

/// Opens the panel with the keys in its field, looking again whether
/// Loquendo can speak.
fn open(app: &mut App) -> Task<Message> {
    let panel = &mut app.tts_panel;
    panel.open = true;
    panel.voice = tts_mic::voice();
    if panel.voice == Voice::Ready {
        panel.installing = false;
    }
    iced::widget::operation::focus(iced::widget::Id::new(FIELD))
}

/// Closes it; what's being said goes on.
fn close(app: &mut App) {
    app.tts_panel.open = false;
    app.tts_panel.recalled = None;
}

/// A key no field took while it's open: Up and Down bring back what was
/// said, Escape closes it.
pub fn key(app: &mut App, named: Option<key::Named>) -> Task<Message> {
    match named {
        Some(key::Named::ArrowUp) => update(app, Event::Recall(true)),
        Some(key::Named::ArrowDown) => update(app, Event::Recall(false)),
        Some(key::Named::Escape) => update(app, Event::Close),
        _ => Task::none(),
    }
}

/// Ctrl+Shift+L toggles the panel wherever the keys are; while it's open
/// and Loquendo speaks, it's drawn again four times a second.
pub fn subscription(app: &App) -> Subscription<Message> {
    let keys = iced::event::listen_with(|event, _, _| match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            repeat: false,
            ..
        }) if toggles(&key, physical_key, modifiers) => Some(message(Event::Toggle)),
        _ => None,
    });
    if app.tts_panel.open && (tts_mic::saying() || tts_mic::waiting() > 0) {
        Subscription::batch([
            keys,
            iced::time::every(Duration::from_millis(250)).map(|_| message(Event::Tick)),
        ])
    } else {
        keys
    }
}

/// The panel, floating at the window's lower right over everything.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let panel = &app.tts_panel;
    if !panel.open {
        return None;
    }
    let ctx = app.ctx();
    let theme = &app.theme;
    let header = row![
        ctx.look.glyph(Icon::Mic, 18, theme.text),
        text(tr("Speak with Loquendo"))
            .size(16)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill),
        controls::action(
            theme,
            tr("Close"),
            Button::Ghost,
            Some(message(Event::Close))
        )
        .small()
        .icon(ctx.look.icon(Icon::X, 14, crate::theme::rgb(theme.text))),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let note = |words: String| {
        text(words)
            .size(13)
            .color(theme.muted)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    };
    let mut body = column![header].spacing(10);
    match panel.voice {
        Voice::Ready => {
            let field = controls::field(
                theme,
                iced::widget::Id::new(FIELD),
                tr("Type what Loquendo should say, then Enter"),
                &panel.draft,
                false,
                true,
            )
            .size(15)
            .padding([8, 10])
            .width(Length::Fill)
            .on_input(|draft| message(Event::Draft(draft)))
            .on_submit(message(Event::Speak));
            let waiting = tts_mic::waiting();
            let busy = tts_mic::saying() || waiting > 0;
            let status = match (busy, waiting) {
                (false, _) => String::new(),
                (true, 0) => tr("Speaking…").to_owned(),
                (true, waiting) => t(format!("Speaking… {waiting} waiting")),
            };
            let buttons = row![
                controls::action(
                    theme,
                    tr("Speak"),
                    Button::Primary,
                    (!panel.draft.trim().is_empty()).then(|| message(Event::Speak)),
                )
                .small()
                .icon(ctx.look.icon(Icon::Send, 14, crate::theme::rgb(theme.text))),
                controls::action(
                    theme,
                    tr("Stop"),
                    Button::Plain,
                    busy.then(|| message(Event::Stop))
                )
                .small()
                .icon(ctx.look.icon(
                    Icon::CircleStop,
                    14,
                    crate::theme::rgb(theme.text)
                )),
                text(status)
                    .size(13)
                    .color(theme.secondary)
                    .width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            let place = match place(app) {
                Place::Call => {
                    tr("Goes into the call through your microphone, and you hear it too.")
                }
                Place::Muted => tr("Your microphone is muted: only you hear it."),
                Place::Away => tr("You're not in a call: only you hear it."),
            };
            body = body
                .push(field)
                .push(buttons)
                .push(note(place.to_owned()))
                .push(note(
                    tr("Up and Down bring back what you said; Esc closes.").to_owned(),
                ));
        }
        Voice::Missing { built_in } => {
            body = body.push(note(
                tr("Loquendo's voice isn't installed in Windows.").to_owned(),
            ));
            if built_in && !panel.installing {
                body = body.push(controls::action(
                    theme,
                    tr("Install the voice"),
                    Button::Primary,
                    Some(message(Event::Install)),
                ));
            } else if built_in {
                body = body.push(note(
                    tr("Windows asks to allow it; open the panel again once it's done.").to_owned(),
                ));
            } else {
                body = body.push(note(
                    tr("This build of BACKCORD doesn't include Loquendo.").to_owned(),
                ));
            }
        }
        Voice::Elsewhere => {
            body = body.push(note(tr("Loquendo speaks on Windows only.").to_owned()));
        }
    }
    let (ground, edge) = (theme.raised, theme.edge);
    let panel = container(body.padding(14))
        .id(PANEL)
        .width(Length::Fill)
        .max_width(WIDTH)
        .style(move |_| crate::style::panel(ground, edge, 8.0));
    Some(
        container(mouse_area(panel).on_press(Message::Nothing))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::End)
            .padding([96, 24])
            .into(),
    )
}
