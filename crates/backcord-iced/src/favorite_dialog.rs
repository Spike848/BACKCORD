//! The Favorites' dialogs (`sidebar/favorites.rs`): a nickname for one of
//! their conversations, shown there alone and kept by Discord with them,
//! and the question before a category of them is deleted, as Discord asks
//! it. Escape, Cancel or a click outside closes either.

use backcord_core::application::{
    Action, AppState, FAVORITE_CATEGORY_NAME, FavoriteChange, MenuChoice,
};
use backcord_iced_kit::{
    dialog::CONFIRM_WIDTH,
    i18n::{t, tr},
};
use iced::{Element, Task, widget::operation};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
};

/// The nickname's field's id.
const FIELD: &str = "favorite-nickname";

/// The dialog while it's open.
#[derive(Debug, PartialEq)]
pub enum Shown {
    /// A conversation's nickname, by its room id: its own name, and the
    /// nickname as typed.
    Nickname {
        room: String,
        own: String,
        typed: String,
    },
    /// A category about to be deleted, by its place id, and its name.
    Delete { category: String, name: String },
}

#[derive(Clone, Debug)]
pub enum Event {
    Name(String),
    /// Save, or Delete.
    Done,
    Close,
}

fn message(event: Event) -> Message {
    Message::FavoriteDialog(event)
}

fn asked(state: &AppState, place: String, choice: MenuChoice) -> Option<Shown> {
    if choice == MenuChoice::DeleteFavoriteCategory {
        let name = state.favorite_category(&place)?.name.clone();
        return Some(Shown::Delete {
            category: place,
            name,
        });
    }
    let typed = state.favorite(&place)?.name.clone();
    let own = state
        .rooms
        .iter()
        .find(|room| room.id == place)?
        .name
        .to_string();
    Some(Shown::Nickname {
        room: place,
        own,
        typed,
    })
}

/// Opens the dialog a menu's row chose, for a conversation or a category.
pub fn open(app: &mut App, place: String, choice: MenuChoice) -> Task<Message> {
    app.favorite_dialog = asked(app.client.state(), place, choice);
    match app.favorite_dialog {
        Some(Shown::Nickname { .. }) => operation::focus(FIELD),
        _ => Task::none(),
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Name(name) => {
            if let Some(Shown::Nickname { typed, .. }) = &mut app.favorite_dialog {
                *typed = name.chars().take(FAVORITE_CATEGORY_NAME).collect();
            }
            Task::none()
        }
        Event::Close => {
            app.favorite_dialog = None;
            Task::none()
        }
        Event::Done => {
            let change = match app.favorite_dialog.take() {
                Some(Shown::Nickname { room, typed, .. }) => {
                    FavoriteChange::Nickname { room, name: typed }
                }
                Some(Shown::Delete { category, .. }) => FavoriteChange::Delete(category),
                None => return Task::none(),
            };
            app.client.dispatch(Action::Favorite(change));
            app.sync()
        }
    }
}

/// The dialog, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let close = || message(Event::Close);
    let (title, mut body, done, kind) = match shown? {
        Shown::Nickname { own, typed, .. } => (
            tr("Change nickname"),
            vec![
                form::heading(theme, tr("Nickname")),
                form::field(theme, FIELD, own.as_str(), typed.as_str())
                    .padding([8.0, 10.0])
                    .on_input(|name| message(Event::Name(name)))
                    .on_submit(message(Event::Done))
                    .into(),
                form::note(
                    theme,
                    tr("Shown in your Favorites alone. Leave it empty for its own name."),
                ),
            ],
            tr("Save"),
            Kind::Primary,
        ),
        Shown::Delete { name, .. } => (
            tr("Delete Category"),
            vec![
                form::note(
                    theme,
                    t(format!(
                        "Are you sure you want to delete {}? This cannot be undone.",
                        name
                    )),
                ),
                form::note(theme, tr("What it holds stays in your Favorites.")),
            ],
            tr("Delete Category"),
            Kind::Danger,
        ),
    };
    body.insert(0, ctx.look.dialog_head(title, close()));
    body.push(buttons([
        action(theme, tr("Cancel"), Kind::Plain, Some(close())).into(),
        action(theme, done, kind, Some(message(Event::Done))).into(),
    ]));
    Some(ctx.look.framed(body, CONFIRM_WIDTH, close()))
}
