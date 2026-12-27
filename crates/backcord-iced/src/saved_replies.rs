//! Saved replies with blanks in the composers (`backcord_core::saved_replies`):
//! Enter on `/name`, its Chat Button or its row in the `/` list puts the text
//! in the composer with its first blank selected, for typing to take its
//! place; Tab and Shift+Tab go round those left, and Enter sends once none
//! is. Which blanks are to fill is kept by room while BACKCORD runs, so braces
//! a person writes themselves are only text; a draft that comes back after a
//! restart is known by the saved reply's words in it.

use std::ops::Range;

use backcord_core::{application::AppState, saved_replies};
use iced::{Task, widget::operation};

use crate::{
    app::{App, Message},
    composer::{COMPOSER, Writing, keep_text, writing},
    ctx::Ctx,
};

/// The blanks of the saved replies put in the composers, by room.
#[derive(Default)]
pub struct Blanks(Vec<(String, Vec<String>)>);

impl Blanks {
    fn names(&self, room: &str) -> &[String] {
        self.0
            .iter()
            .find(|(kept, _)| kept == room)
            .map_or(&[], |(_, names)| names)
    }

    fn add(&mut self, room: String, names: Vec<String>) {
        if names.is_empty() {
            return;
        }
        match self.0.iter_mut().find(|(kept, _)| *kept == room) {
            Some((_, kept)) => {
                for name in names {
                    if !kept.contains(&name) {
                        kept.push(name);
                    }
                }
            }
            None => self.0.push((room, names)),
        }
    }

    fn forget(&mut self, room: &str) {
        self.0.retain(|(kept, _)| kept != room);
    }

    /// Those to fill in `text`, written in `room`.
    fn of(&self, room: &str, text: &str) -> Vec<Range<usize>> {
        let kept = self.names(room);
        if kept.is_empty() {
            saved_replies::left(text, &saved_replies::still_open(text))
        } else {
            saved_replies::left(text, kept)
        }
    }

    /// The account was left, and its rooms with it.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// The room the composer `which` writes in: the open one, or the one beside.
fn room_of(state: &AppState, which: Writing) -> Option<&str> {
    match which {
        Writing::Draft => state.selected.as_deref(),
        Writing::Aside => state.aside.as_ref().map(|aside| aside.room.as_str()),
        _ => None,
    }
}

/// Where the blanks left to fill in the composer `which` are.
fn left(ctx: Ctx<'_>, which: Writing) -> Vec<Range<usize>> {
    let Some(room) = room_of(ctx.state, which) else {
        return Vec::new();
    };
    if !ctx.layout.prefs.reply_blanks.unwrap_or(false)
        || crate::commands::command(ctx.state, which).is_some()
    {
        return Vec::new();
    }
    ctx.composer.blanks.of(room, &writing(ctx, which).text())
}

/// Schedule in Schedule Message's dialog: with a blank left to fill in a
/// message from the composer, the dialog says so and it isn't scheduled.
pub fn held_from_schedule(app: &mut App) -> bool {
    let dialog = app.client.app.state.scheduled.dialog.as_mut();
    let Some(dialog) = dialog.filter(|dialog| dialog.editing.is_none()) else {
        return false;
    };
    let open = app.layout.prefs.reply_blanks.unwrap_or(false)
        && !app
            .composer
            .blanks
            .of(&dialog.room, &dialog.text)
            .is_empty();
    if open {
        dialog.error = Some(saved_replies::UNFILLED);
    }
    open
}

/// A message was scheduled: with nothing left in its room's composer, its
/// blanks go too.
pub fn scheduled(app: &mut App, room: &str) {
    if app.client.state().draft_in(room).is_empty() {
        app.composer.blanks.forget(room);
    }
}

/// Whether Tab goes to a blank of the composer `which`.
pub fn filling(ctx: Ctx<'_>, which: Writing) -> bool {
    !left(ctx, which).is_empty()
}

/// Whether Enter sends though the `/` list shows: the lit row is the saved
/// reply written out in full, which Enter takes as it does with no list.
pub fn sends(ctx: Ctx<'_>, which: Writing) -> bool {
    if !ctx.layout.prefs.reply_blanks.unwrap_or(false) {
        return false;
    }
    let suggest = &ctx.composer.suggest;
    if suggest.field == which && suggest.moved {
        return false;
    }
    let Some(list) = crate::commands::command_list(ctx, which) else {
        return false;
    };
    let lit = if suggest.field == which {
        suggest.lit(list.rows.len())
    } else {
        0
    };
    list.rows.get(lit).is_some_and(|row| {
        let typed = writing(ctx, which).text();
        let name = typed.strip_prefix('/').unwrap_or_default();
        row.saved && name.to_lowercase() == row.name
    })
}

/// The composer's text changed: with nothing left of it, no blank is either.
pub fn follow(app: &mut App, which: Writing, text: &str) {
    if text.is_empty()
        && let Some(room) = room_of(app.client.state(), which)
    {
        app.composer.blanks.forget(room);
    }
}

/// Enter: a blank left to fill is selected and nothing goes, and a saved
/// reply written as `/name` with some still to fill takes the composer.
/// `None` for a message that goes as it is.
pub fn enter(app: &mut App, which: Writing) -> Option<Task<Message>> {
    let state = app.client.state();
    let room = room_of(state, which)?.to_owned();
    if crate::commands::command(state, which).is_some() {
        return None;
    }
    let text = writing(app.ctx(), which).text();
    if let Some(blank) = left(app.ctx(), which).into_iter().next() {
        let why = saved_replies::refusal(&text[saved_replies::inner(&blank)]);
        writing(app.ctx(), which).select(blank);
        app.client.app.state.notice = Some(why);
        return Some(app.sync());
    }
    let filled = app.client.app.saved_reply(&room, text.trim());
    let Some(filled) = filled.filter(|filled| !filled.open.is_empty()) else {
        app.composer.blanks.forget(&room);
        return None;
    };
    put(app, which, room, 0..text.len(), filled);
    Some(app.sync())
}

/// Tab or Shift+Tab: the next or the last blank left, round from the last to
/// the first. `None` with none to go to.
pub fn tab(app: &App, which: Writing, back: bool) -> Option<Task<Message>> {
    let mut blanks = left(app.ctx(), which);
    let field = writing(app.ctx(), which);
    let caret = field.caret();
    let from = field.selected().unwrap_or(caret..caret);
    let next = if back {
        blanks.iter().rposition(|blank| blank.end <= from.start)
    } else {
        blanks.iter().position(|blank| blank.start >= from.end)
    };
    let next = next.or(if back {
        blanks.len().checked_sub(1)
    } else {
        Some(0)
    })?;
    if next >= blanks.len() {
        return None;
    }
    field.select(blanks.swap_remove(next));
    Some(Task::none())
}

/// A Chat Button's saved reply with blanks to fill goes in at the composer's
/// caret, beside what's written there. `None` for one that's sent at once.
pub fn button(app: &mut App, name: &str) -> Option<Task<Message>> {
    let which = Writing::Draft;
    let state = app.client.state();
    let room = room_of(state, which)?.to_owned();
    if !state.can_write_in(&room) || crate::commands::command(state, which).is_some() {
        return None;
    }
    let filled = app.client.app.saved_reply(&room, &format!("/{name}"));
    let filled = filled.filter(|filled| !filled.open.is_empty())?;
    let field = writing(app.ctx(), which);
    let caret = field.caret();
    let taken = field.selected().unwrap_or(caret..caret);
    put(app, which, room, taken, filled);
    Some(Task::batch([app.sync(), operation::focus(COMPOSER)]))
}

/// The `/` list's saved reply `name` was picked, and the core put its text
/// in the composer: its first blank is selected.
pub fn picked(app: &mut App, which: Writing, name: &str) {
    let Some(room) = room_of(app.client.state(), which).map(str::to_owned) else {
        return;
    };
    let Some(filled) = app.client.app.saved_reply(&room, &format!("/{name}")) else {
        return;
    };
    app.composer.blanks.add(room, filled.open);
    if let Some(blank) = left(app.ctx(), which).into_iter().next() {
        writing(app.ctx(), which).select(blank);
    }
}

/// Puts `filled` in place of `taken` of the composer's text, its first blank
/// selected: one step to undo.
fn put(
    app: &mut App,
    which: Writing,
    room: String,
    taken: Range<usize>,
    filled: saved_replies::Filled,
) {
    let text = writing(app.ctx(), which).text();
    let (before, after) = (&text[..taken.start], &text[taken.end..]);
    let text = format!("{before}{}{after}", filled.text);
    let selected = saved_replies::left(&filled.text, &filled.open)
        .into_iter()
        .next()
        .map_or(0..0, |blank| {
            taken.start + blank.start..taken.start + blank.end
        });
    writing(app.ctx(), which).replace_selecting(&text, selected);
    keep_text(app, which, text);
    app.composer.blanks.add(room, filled.open);
    app.composer.suggest.clear(&mut app.client);
}
