//! Floating Notes, in Plugins: a notepad over the window for the channel or
//! DM open when it's opened, its pencil on the header turning it on and
//! off, or for any server, channel or DM from its menu. Each place's notes
//! are kept in `layout.json` by its id, here only. A server's first line shows
//! in its tooltip on the rail.

use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, text, text_editor},
};

use backcord_core::{
    application::{Action, AppState},
    backcord_discord::kept_secrets::is_sealed,
};

use crate::app::{App, Message};
use crate::widgets::press::ByKeys as _;

/// The notepad's size.
pub const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 260.0;
/// The most letters of a note's first line a tooltip shows.
const LINE_MOST: usize = 120;

#[derive(Clone, Debug)]
pub enum Event {
    Toggle,
    /// The notes of a server, a channel or a DM, by its id.
    Open(String),
    Edit(text_editor::Action),
    Close,
}

/// Whether it's open, for which place, and what it holds.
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

/// Whether the notepad opens from here: a chat window (Pop Out Chat) writes
/// no settings, so what's typed there would be lost.
pub fn offers(prefs: &crate::layout::Prefs) -> bool {
    on(prefs) && !crate::chatwin::is_child()
}

/// What's written for the place `id`; one sealed on another computer is
/// none.
fn written<'p>(prefs: &'p crate::layout::Prefs, id: &str) -> &'p str {
    prefs
        .notes_by_room
        .get(id)
        .map(String::as_str)
        .filter(|note| !is_sealed(note))
        .unwrap_or("")
}

/// The first line of the note of `id`, for a tooltip, while the plug-in is
/// on.
pub fn first_line(prefs: &crate::layout::Prefs, id: &str) -> Option<String> {
    if !on(prefs) {
        return None;
    }
    let mut lines = written(prefs, id).lines().map(str::trim);
    let line = lines.find(|line| !line.is_empty())?;
    let mut short: String = line.chars().take(LINE_MOST).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    Some(short)
}

/// The name of the server, channel or DM `id`.
fn name_of(state: &AppState, id: &str) -> String {
    let server = state.servers.iter().find(|server| server.id == id);
    let room = || state.rooms.iter().find(|room| room.id == id);
    server
        .map(|server| server.name.clone())
        .or_else(|| room().map(|room| room.name.clone()))
        .unwrap_or_default()
}

impl App {
    pub fn notes_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Toggle => {
                if self.notes.open {
                    self.notes.open = false;
                    return Task::none();
                }
                if let Some(room) = self.client.state().selected.clone() {
                    return self.open_notes(room);
                }
            }
            Event::Open(place) => return self.open_notes(place),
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

    /// The notepad with the notes of `place`; not with those that don't open,
    /// which what's typed would take the place of.
    fn open_notes(&mut self, place: String) -> Task<Message> {
        let there = self.layout.prefs.notes_by_room.get_mut(&place);
        if !crate::layout::reads(self.client.root(), &place, there) {
            let why = backcord_iced_kit::i18n::tr(crate::layout::SEALED);
            self.client.dispatch(Action::Notice(why.to_owned()));
            return self.sync();
        }
        let kept = written(&self.layout.prefs, &place);
        self.notes = Notes {
            open: true,
            title: name_of(self.client.state(), &place),
            content: text_editor::Content::with_text(kept),
            room: place,
        };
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
