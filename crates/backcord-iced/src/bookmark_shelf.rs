//! Two of Chat's settings, both off until turned on. Bookmark Folders: a row
//! of folders over the inbox's Bookmarks, one shown at a time, made and
//! deleted there, each bookmark put in one from its card. Pin for Me: a
//! message pinned from its menu on top of its chat for this account alone,
//! in a strip over the messages: the latest one, a click showing it where it
//! is, and a list of the others. What they keep is the core's
//! (`application/bookmark_shelf.rs`), on this computer.

use backcord_core::{
    application::{Action, AppState, FOLDER_NAME, ShelfInput},
    chat::{Bookmark, notification_text},
    extras,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{button, column, container, row, tooltip},
};

use crate::{
    app::{App, Message},
    controls::{self, Check, Kind, action, lit_style},
    ctx::Ctx,
    elide::elide,
    form,
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
    style::fill,
    widgets::{press::key_button, scroll_view},
    window_bar::{Inbox, Tab},
};

/// The new folder's name field.
const NAME_FIELD: &str = "bookmark-folder-name";
/// The folders' tallest, a few rows of them; more scroll.
const FOLDERS_MOST: f32 = 120.0;
/// How much of a pin's text its line reads, in characters.
const PIN_TEXT: usize = 200;

/// The menus' rows, by their key: a message's pin and its undoing, a
/// bookmark in no folder or in a new one, and before a folder's name or a
/// pin's item.
const PIN: &str = "pin";
const UNPIN: &str = "unpin";
const NO_FOLDER: &str = "none";
const NEW_FOLDER: &str = "new";
const IN: &str = "in:";
const GO: &str = "go:";

#[derive(Clone, Debug)]
pub enum Event {
    /// Show one folder's bookmarks, or all.
    Folder(Option<String>),
    /// Open the new folder's field, or close it.
    Naming(bool),
    Name(String),
    Make,
    /// Delete the folder shown.
    Delete,
    /// Choose the bookmark's folder, by its item.
    Place(String),
    /// Show a pin where it is, unpin it, or list the chat's.
    Go(String),
    Unpin(String),
    Pins,
    /// Read them from disk again, as they couldn't be.
    ReadAgain,
}

/// What the inbox's Bookmarks shows of them.
#[derive(Default)]
pub struct Shown {
    folder: Option<String>,
    /// The new folder's name while it's being written, and the bookmark
    /// to put in it.
    naming: Option<String>,
    item: Option<String>,
}

fn message(event: Event) -> Message {
    Message::Bar(crate::window_bar::Event::Shelf(event))
}

fn dispatch(app: &mut App, input: ShelfInput) {
    app.client.dispatch(Action::Shelf(input));
}

/// How long after a read that couldn't they're read again.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether something that shows them is on: either, or Birthdays, whose
/// days are read with them.
fn wanted() -> bool {
    extras::bookmark_folders()
        || extras::pin_for_me()
        || backcord_core::backcord_discord::people_plus::birthdays_on()
}

/// Has the core read them again a while after it couldn't, until it can;
/// no timer otherwise.
pub fn subscription(app: &App) -> Option<iced::Subscription<Message>> {
    (wanted() && app.client.state().bookmarks.shelf.failed())
        .then(|| iced::time::every(AGAIN).map(|_| message(Event::ReadAgain)))
}

/// Has the core read them once something shows them, when it hasn't for this
/// account.
pub fn sync(app: &mut App) {
    if wanted() && app.client.state().shelf_unread() {
        dispatch(app, ShelfInput::Read { again: false });
    }
}

/// Has the core read them again as the inbox's Bookmarks opens.
pub fn load(app: &mut App) {
    if wanted() {
        dispatch(app, ShelfInput::Read { again: true });
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::ReadAgain => {
            dispatch(app, ShelfInput::Read { again: true });
            app.sync()
        }
        Event::Folder(folder) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.shelf.folder = folder;
            }
            Task::none()
        }
        Event::Naming(open) => name_one(app, open, None),
        Event::Name(name) => {
            if let Some(naming) = app
                .inbox
                .as_mut()
                .and_then(|inbox| inbox.shelf.naming.as_mut())
            {
                *naming = name.chars().take(FOLDER_NAME).collect();
            }
            Task::none()
        }
        Event::Make => {
            let Some(shown) = app.inbox.as_mut().map(|inbox| &mut inbox.shelf) else {
                return Task::none();
            };
            let Some(name) = shown.naming.take_if(|name| !name.trim().is_empty()) else {
                return Task::none();
            };
            let item = shown.item.take();
            dispatch(app, ShelfInput::NewFolder { name, item });
            app.sync()
        }
        Event::Delete => {
            let folder = app
                .inbox
                .as_mut()
                .and_then(|inbox| inbox.shelf.folder.take());
            if let Some(folder) = folder {
                dispatch(app, ShelfInput::DeleteFolder(folder));
            }
            app.sync()
        }
        Event::Place(item) => {
            let rows = folder_rows(app.client.state(), &item);
            open_menu(app, Some(item), rows)
        }
        Event::Go(item) => go(app, item),
        Event::Unpin(item) => {
            dispatch(
                app,
                ShelfInput::Pin {
                    item,
                    pinned: false,
                },
            );
            app.sync()
        }
        Event::Pins => {
            let rows = pin_rows(app.client.state());
            open_menu(app, None, rows)
        }
    }
}

/// Opens the new folder's field, for `item`, or closes it.
fn name_one(app: &mut App, open: bool, item: Option<String>) -> Task<Message> {
    if let Some(inbox) = &mut app.inbox {
        inbox.shelf.naming = open.then(String::new);
        inbox.shelf.item = item;
    }
    if open {
        iced::widget::operation::focus(NAME_FIELD)
    } else {
        Task::none()
    }
}

/// Shows a pin of the open chat where it is.
fn go(app: &mut App, item: String) -> Task<Message> {
    if let Some(room) = app.client.state().selected.clone() {
        app.client.dispatch(Action::JumpInRoom { room, item });
    }
    app.sync()
}

fn open_menu(app: &mut App, item: Option<String>, rows: Vec<MenuRow>) -> Task<Message> {
    app.win.menu = Some(Menu {
        item,
        ..Menu::new(app.pressed.get(), rows)
    });
    iced::widget::operation::focus(crate::app::NOBODY)
}

/// The folders to put the bookmark `item` in, the one it's in ticked.
fn folder_rows(state: &AppState, item: &str) -> Vec<MenuRow> {
    let shelf = &state.bookmarks.shelf;
    let now = shelf.folder_of(item);
    let ticked = |on: bool| if on { Check::Current } else { Check::None };
    let mut rows = vec![MenuRow {
        check: ticked(now.is_none()),
        ..MenuRow::plain(MenuAct::BookmarkShelf, tr("No folder")).key(NO_FOLDER)
    }];
    rows.extend(shelf.folders.iter().map(|folder| MenuRow {
        check: ticked(now == Some(folder.as_str())),
        ..MenuRow::plain(MenuAct::BookmarkShelf, folder.clone()).key(format!("{IN}{folder}"))
    }));
    rows.push(MenuRow {
        separated: true,
        ..MenuRow::plain(MenuAct::BookmarkShelf, tr("New folder")).key(NEW_FOLDER)
    });
    rows
}

/// The open chat's pins, each shown where it is by a click.
fn pin_rows(state: &AppState) -> Vec<MenuRow> {
    let room = state.selected.as_deref().unwrap_or_default();
    state
        .pins_for_me(room)
        .into_iter()
        .map(|pin| MenuRow {
            subtitle: Some(line(pin).into()),
            ..MenuRow::plain(MenuAct::BookmarkShelf, author(pin).to_owned())
                .key(format!("{GO}{}", pin.item))
        })
        .collect()
}

/// A message's menu's row: Pin for me, or its undoing.
pub fn message_row(pinned: bool) -> MenuRow {
    if pinned {
        MenuRow::new(MenuAct::BookmarkShelf, tr("Unpin for me"), Icon::PinOff).key(UNPIN)
    } else {
        MenuRow::new(MenuAct::BookmarkShelf, tr("Pin for me"), Icon::Pin).key(PIN)
    }
}

/// A row chosen, by its key, in a menu over the message `item`.
pub fn choose(app: &mut App, item: String, key: &str) -> Task<Message> {
    let input = match key {
        PIN => ShelfInput::Pin { item, pinned: true },
        UNPIN => ShelfInput::Pin {
            item,
            pinned: false,
        },
        NO_FOLDER => ShelfInput::Place { item, folder: None },
        NEW_FOLDER => return name_one(app, true, Some(item)),
        key => {
            if let Some(pin) = key.strip_prefix(GO) {
                return go(app, pin.to_owned());
            }
            let Some(folder) = key.strip_prefix(IN) else {
                return Task::none();
            };
            ShelfInput::Place {
                item,
                folder: Some(folder.to_owned()),
            }
        }
    };
    dispatch(app, input);
    app.sync()
}

/// The folder shown, while it's there.
fn folder<'a>(state: &AppState, inbox: &'a Inbox) -> Option<&'a str> {
    let folder = inbox.shelf.folder.as_deref()?;
    let there = state
        .bookmarks
        .shelf
        .folders
        .iter()
        .any(|one| one == folder);
    (extras::bookmark_folders() && inbox.tab == Tab::Bookmarks && there).then_some(folder)
}

/// Whether the folder shown has the bookmark `item`.
pub fn shows(state: &AppState, inbox: &Inbox, item: &str) -> bool {
    folder(state, inbox).is_none_or(|folder| state.bookmarks.shelf.folder_of(item) == Some(folder))
}

/// The folders over the inbox's Bookmarks, and the new one's field.
pub fn folders<'a>(app: &'a App, inbox: &'a Inbox) -> Option<Element<'a, Message>> {
    if !extras::bookmark_folders() || inbox.tab != Tab::Bookmarks {
        return None;
    }
    let theme = &app.theme;
    let state = app.client.state();
    let shown = folder(state, inbox);
    let chip = |label: &'a str, folder: Option<&'a str>| -> Element<'a, Message> {
        let kind = if folder == shown {
            Kind::Primary
        } else {
            Kind::Ghost
        };
        let event = Event::Folder(folder.map(str::to_owned));
        action(theme, label, kind, Some(message(event)))
            .small()
            .into()
    };
    let mut chips = vec![chip(tr("All"), None)];
    chips.extend(
        state
            .bookmarks
            .shelf
            .folders
            .iter()
            .map(String::as_str)
            .map(|folder| chip(folder, Some(folder))),
    );
    let tool = |icon: Icon, label: &'static str, event: Event| {
        crate::window_bar::inbox_tool(app, icon, label, crate::window_bar::Event::Shelf(event))
    };
    let naming = inbox.shelf.naming.as_deref();
    chips.push(tool(
        Icon::FolderPlus,
        tr("New folder"),
        Event::Naming(naming.is_none()),
    ));
    if shown.is_some() {
        chips.push(tool(Icon::Trash, tr("Delete folder"), Event::Delete));
    }
    let mut parts =
        column![container(scroll_view(form::buttons(chips))).max_height(FOLDERS_MOST)].spacing(8);
    if let Some(name) = naming {
        let made = (!name.trim().is_empty()).then(|| message(Event::Make));
        parts = parts.push(
            row![
                form::field(theme, NAME_FIELD, tr("Folder name"), name)
                    .on_input(|name| message(Event::Name(name)))
                    .on_submit(message(Event::Make)),
                action(
                    theme,
                    tr("Cancel"),
                    Kind::Ghost,
                    Some(message(Event::Naming(false)))
                )
                .small(),
                action(theme, tr("Create"), Kind::Primary, made).small(),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    Some(container(parts).padding([8, 12]).width(Length::Fill).into())
}

/// A bookmark's button for its folder, on its card.
pub fn folder_tool<'a>(app: &'a App, item: &str) -> Option<Element<'a, Message>> {
    if !extras::bookmark_folders() {
        return None;
    }
    let label = app
        .client
        .state()
        .bookmarks
        .shelf
        .folder_of(item)
        .unwrap_or(tr("Put in a folder"));
    Some(crate::window_bar::inbox_tool(
        app,
        Icon::Folder,
        label,
        crate::window_bar::Event::Shelf(Event::Place(item.to_owned())),
    ))
}

/// Who wrote a pin.
fn author(pin: &Bookmark) -> &str {
    pin.message
        .as_ref()
        .map_or("", |message| message.author.as_str())
}

/// What a pin says on one line, its spoilers hidden; what it is, when it
/// has no words.
pub(crate) fn line(pin: &Bookmark) -> String {
    let Some(message) = &pin.message else {
        return String::new();
    };
    // Hidden before it's cut, which could part a spoiler's bars.
    let words: String = backcord_core::spoiler::hide(&message.text)
        .chars()
        .take(PIN_TEXT)
        .collect();
    let words = notification_text(&words).replace('\n', " ");
    if !words.trim().is_empty() {
        return words;
    }
    if let Some(kind) = message.kind {
        return tr(kind).to_owned();
    }
    match (&message.picture, message.files) {
        (Some(_), _) => tr("A picture").to_owned(),
        (None, 0) => String::new(),
        (None, 1) => tr("1 file").to_owned(),
        (None, files) => t(format!("{files} files")),
    }
}

/// Pin for Me's strip over the open chat's messages: the latest pin, how
/// many more there are, and its undoing. Not while Stream Proof hides the
/// messages.
pub fn pins_view<'a>(cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if !extras::pin_for_me() || cx.stream_hidden {
        return None;
    }
    let theme = cx.look.theme;
    let pins = cx.state.pins_for_me(cx.state.selected.as_deref()?);
    let pin = *pins.first()?;
    let go = message(Event::Go(pin.item.clone()));
    let words = format!("{}: {}", author(pin), line(pin));
    let face = button(
        row![
            cx.look.glyph(Icon::Pin, 16, theme.muted),
            container(elide(words).size(14).color(theme.secondary))
                .width(Length::Fill)
                .clip(true),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([6, 8])
    .width(Length::Fill)
    .on_press(go.clone())
    .style(lit_style(None, theme.wash(0.06), 6.0));
    let mut strip = row![
        container(key_button(
            tr("Pinned for you: show it"),
            theme.text,
            6.0,
            Some(go),
            face
        ))
        .width(Length::Fill)
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if pins.len() > 1 {
        let all = action(
            theme,
            format!("+{}", pins.len() - 1),
            Kind::Ghost,
            Some(message(Event::Pins)),
        )
        .small();
        strip = strip.push(
            tooltip(
                all,
                controls::tip(theme, tr("All you pinned here")),
                tooltip::Position::Bottom,
            )
            .gap(4),
        );
    }
    strip = strip.push(
        cx.look
            .icon_button(
                Icon::X,
                tr("Unpin for me"),
                message(Event::Unpin(pin.item.clone())),
            )
            .below(),
    );
    let ground = theme.wash(0.03);
    Some(
        container(strip)
            .padding([2, 8])
            .width(Length::Fill)
            .style(move |_| fill(ground))
            .into(),
    )
}
