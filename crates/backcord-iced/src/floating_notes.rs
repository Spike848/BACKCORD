//! Floating Notes, in Plugins: a notepad over the window for the channel or
//! DM open when it's opened, its pencil on the header turning it on and
//! off. Each conversation's notes are kept in `layout.json`, here only.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, text, text_editor},
};

use crate::app::{App, Message};
use crate::widgets::press::ByKeys as _;

/// The notepad's size.
pub const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 260.0;

#[derive(Clone, Debug)]
pub enum Event {
    Toggle,
    Edit(text_editor::Action),
    Close,
}

/// Whether it's open, for which conversation, and what it holds.
#[derive(Default)]
pub struct Notes {
    pub open: bool,
    room: String,
    title: String,
    content: text_editor::Content,
}

/// Whether the plug-in is on.
pub fn on(prefs: &crate::layout::Prefs) -> bool {
    prefs.floating_notes.unwrap_or(false)
}

impl App {
    pub fn notes_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Toggle => {
                if self.notes.open {
                    self.notes.open = false;
                    return Task::none();
                }
                let state = self.client.state();
                let Some(room) = state.selected.clone() else {
                    return Task::none();
                };
                let title = state
                    .selected_room()
                    .map(|found| found.name.clone())
                    .unwrap_or_default();
                let kept = self
                    .layout
                    .prefs
                    .notes_by_room
                    .get(&room)
                    .cloned()
                    .unwrap_or_default();
                self.notes = Notes {
                    open: true,
                    room,
                    title,
                    content: text_editor::Content::with_text(&kept),
                };
            }
            Event::Edit(action) => {
                let edit = action.is_edit();
                self.notes.content.perform(action);
                if edit {
                    let written = self.notes.content.text();
                    let written = written.trim_end().to_owned();
                    let notes = &mut self.layout.prefs.notes_by_room;
                    if written.is_empty() {
                        notes.remove(&self.notes.room);
                    } else {
                        notes.insert(self.notes.room.clone(), written);
                    }
                    let kept = notes.clone();
                    crate::layout::store(self.client.root(), "notes_by_room", kept);
                }
            }
            Event::Close => self.notes.open = false,
        }
        Task::none()
    }
}

/// The notepad, while it's open.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    if !app.notes.open || !on(&app.layout.prefs) {
        return None;
    }
    let theme = app.ctx().look.theme;
    let title = if app.notes.title.is_empty() {
        backcord_iced_kit::i18n::tr("Notes").to_owned()
    } else {
        format!(
            "{} · {}",
            backcord_iced_kit::i18n::tr("Notes"),
            app.notes.title
        )
    };
    let close = button(text("✕").size(14).color(theme.muted))
        .padding([2, 8])
        .style(crate::controls::lit_style(None, theme.active, 4.0))
        .on_press(Message::Notes(Event::Close))
        .by_keys(backcord_iced_kit::i18n::tr("Close"), theme.text);
    let head = row![
        crate::elide::elide(title)
            .size(14)
            .font(crate::fonts::BOLD)
            .color(theme.text),
        close
    ]
    .align_y(Alignment::Center);
    let editor = text_editor(&app.notes.content)
        .placeholder(backcord_iced_kit::i18n::tr(
            "Write anything: only you see it, here.",
        ))
        .on_action(|action| Message::Notes(Event::Edit(action)))
        .height(Length::Fill)
        .size(14);
    let (ground, edge) = (theme.panel, theme.line);
    Some(
        container(column![head, editor].spacing(8))
            .padding(10)
            .width(WIDTH)
            .height(HEIGHT)
            .style(move |_| crate::style::outlined(ground, edge, 8.0))
            .into(),
    )
}
