//! A title and a note for this account's stream, written in Go Live's window
//! and posted to the call's chat by a click in the stream's menu, never by
//! themselves: Discord's streams have neither. They're kept in memory alone,
//! until the stream ends.

use backcord_core::application::Action;
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Task,
    widget::{column, row, text},
};

use super::popups::{ShareEvent, popup_row};
use crate::{
    app::{App, Message},
    controls::Check,
    form,
    pictures::Icon,
};

pub(crate) const TITLE_FIELD: &str = "stream-title";
pub(crate) const NOTE_FIELD: &str = "stream-note";
/// The longest of each, in characters.
const TITLE_MOST: usize = 100;
const NOTE_MOST: usize = 500;

/// What's written for the stream, and what became of it.
#[derive(Default)]
pub struct Words {
    pub title: String,
    pub note: String,
    /// Posted for this stream already.
    pub posted: bool,
    /// The stream they're for has been seen going on.
    live: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    Title(String),
    Note(String),
    /// Post them to the call's chat.
    Post,
}

impl Words {
    /// The message they make: the title in bold, the note under it; none
    /// with nothing written.
    pub fn message(&self) -> Option<String> {
        let (title, note) = (self.title.trim(), self.note.trim());
        match (title.is_empty(), note.is_empty()) {
            (true, true) => None,
            (false, true) => Some(format!("**{title}**")),
            (true, false) => Some(note.to_owned()),
            (false, false) => Some(format!("**{title}**\n{note}")),
        }
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let words = &mut app.call.stream_words;
    match event {
        Event::Title(written) => words.title = written.chars().take(TITLE_MOST).collect(),
        Event::Note(written) => words.note = written.chars().take(NOTE_MOST).collect(),
        Event::Post => return post(app),
    }
    Task::none()
}

/// Posts them once, where the call's chat takes a message now.
fn post(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let Some(room) = state.voice.room.clone() else {
        return Task::none();
    };
    let words = &app.call.stream_words;
    if words.posted || state.voice.sharing.is_none() || state.send_refusal(&room).is_some() {
        return Task::none();
    }
    let Some(text) = words.message() else {
        return Task::none();
    };
    // Secret Guard: what it finds isn't posted, and the window says so.
    if let Some(why) = crate::sendguard::unasked_refusal(&app.layout.prefs, &text) {
        app.client.dispatch(Action::Notice(tr(why).to_owned()));
        return app.sync();
    }
    app.call.stream_words.posted = true;
    app.client
        .dispatch(Action::ReplyFromNotification { room, text });
    app.sync()
}

/// They go as the stream they're for ends.
pub(super) fn follow(app: &mut App) {
    let live = app.client.state().voice.sharing.is_some();
    let words = &mut app.call.stream_words;
    if live {
        words.live = true;
    } else if words.live {
        *words = Words::default();
    }
}

/// Go Live's two fields, side by side, and what becomes of what's written
/// there.
pub(super) fn fields<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let words = &ctx.call.stream_words;
    let write = |event: Event| Message::Call(super::Event::Share(ShareEvent::Words(event)));
    let title = form::field(theme, TITLE_FIELD, tr("Stream title"), &words.title)
        .on_input(move |written| write(Event::Title(written)));
    let note = form::field(theme, NOTE_FIELD, tr("Stream note"), &words.note)
        .on_input(move |written| write(Event::Note(written)));
    let mut all = column![row![title, note].spacing(8)].spacing(6);
    if words.message().is_some() {
        all = all.push(
            text(tr(
                "Nobody sees them until you post them to the call's chat, from the stream's menu.",
            ))
            .size(12)
            .color(theme.muted),
        );
    }
    all.into()
}

/// The stream's menu's line that posts them; none with nothing written.
pub(super) fn line<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let words = &ctx.call.stream_words;
    words.message()?;
    let room = ctx.state.voice.room.as_deref()?;
    let refused = ctx.state.send_refusal(room).is_some();
    let named = if words.title.trim().is_empty() {
        words.note.trim()
    } else {
        words.title.trim()
    };
    let under = if words.posted {
        tr("Posted")
    } else if refused {
        tr("You can't write in the call's chat now")
    } else {
        named
    };
    let post = Message::Call(super::Event::Share(ShareEvent::Words(Event::Post)));
    Some(popup_row(
        ctx,
        tr("Post title and note in chat"),
        Some(under.into()),
        Some(Icon::Chat),
        Check::None,
        (!words.posted && !refused).then_some(post),
    ))
}
