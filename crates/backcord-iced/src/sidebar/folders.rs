//! The DM home's folders and picks: DMs picked with Ctrl and a click, lit,
//! whose menu (a right click on any of them) pins them, unpins them, puts
//! them in a new folder or takes them out of theirs; a folder's heading,
//! which folds and opens it, renames it in place and opens its menu; and
//! where DMs dragged (`arrange.rs`) land: onto a folder, into it; onto a
//! DM in one, into that one; onto a pinned DM, pinned; onto another DM, in
//! a new folder with it; onto the "Direct Messages" heading, out of their
//! folders and unpinned. Folders and pins are the core's, kept in
//! `layout.json` (`person_menu::keep_pins`).

use backcord_core::application::{Action, DmFolderChange, MenuChoice};
use iced::{
    Alignment, Element, Length, Point, Task,
    widget::{Space, container, mouse_area, operation, row, text, text_input},
};

use crate::{
    app::{App, Message, NOBODY},
    arrange::DmTarget,
    controls::{ROW_COUNT, count_pill},
    elide::elide,
    fonts::SEMIBOLD,
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
    style::rounded,
    widgets::{Drags, RightPress},
};

use super::{DM_FOLDER, Event, ROW_RADIUS, SideRow, dm_tall, favorites};

/// The field a folder is renamed in.
pub const RENAME: &str = "dm-folder-name";

impl<'a> super::View<'a> {
    /// A folder's heading: its chevron, folder and name (or the field it's
    /// renamed in), how many DMs it lists, and their mentions.
    pub(super) fn dm_folder_row(self, row: &'a SideRow) -> Element<'a, Message> {
        let SideRow::DmFolder {
            id,
            name,
            count,
            collapsed,
            unread,
            badge,
        } = row
        else {
            return Space::new().into();
        };
        let (id, name, count, collapsed, unread) =
            (id.as_str(), name.as_str(), *count, *collapsed, *unread);
        // A category of the Favorites: no folder, and Discord's words.
        let favorite = super::favorites::is_category(id);
        let unnamed = if favorite {
            backcord_iced_kit::i18n::tr("Category Name")
        } else {
            backcord_iced_kit::i18n::tr("Folder name")
        };
        let theme = self.cx.look.theme;
        let pointed = self.cx.pointed.side.as_deref() == Some(id);
        let ink = if unread {
            theme.text
        } else if pointed {
            theme.secondary
        } else {
            theme.muted
        };
        let label: Element<'a, Message> = match &self.s.renaming {
            Some((folder, typed)) if folder == id => {
                let (ground, value, hint, selection) =
                    (theme.field, theme.text, theme.muted, theme.selection);
                text_input(unnamed, typed)
                    .id(RENAME)
                    .on_input(|typed| Message::Side(Event::FolderName(typed)))
                    .on_submit(Message::Side(Event::FolderRenamed))
                    .size(14)
                    .padding([3, 6])
                    .style(move |_, _| text_input::Style {
                        background: ground.into(),
                        border: crate::style::round(4),
                        icon: value,
                        placeholder: hint,
                        value,
                        selection,
                    })
                    .into()
            }
            _ => {
                let shown = match name {
                    "" if favorite => unnamed,
                    "" => backcord_iced_kit::i18n::tr("New folder"),
                    _ => name,
                };
                elide(shown).size(14).font(SEMIBOLD).color(ink).into()
            }
        };
        let mut face = row![self.cx.look.chevron::<Message>(!collapsed, 12, ink)]
            .spacing(6)
            .align_y(Alignment::Center);
        if !favorite {
            face = face.push(self.cx.look.glyph(Icon::Folder, 16, ink));
        }
        face = face
            .push(container(label).width(Length::Fill))
            .push(text(count.to_string()).size(12).color(theme.muted));
        if !badge.is_empty() {
            face = face.push(count_pill(theme, badge, ROW_COUNT, None));
        }
        let ground = if pointed {
            theme.hover
        } else {
            iced::Color::TRANSPARENT
        };
        let area = mouse_area(
            container(face)
                .padding([0, 8])
                .height(DM_FOLDER)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .style(move |_| rounded(ground, ROW_RADIUS)),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_enter(Message::Side(Event::Point(id.to_owned(), true)))
        .on_exit(Message::Side(Event::Point(id.to_owned(), false)));
        let (folder, spot) = (id.to_owned(), self.cx.pressed);
        RightPress::new(area, move |_| {
            Message::Side(Event::Menu(folder.clone(), spot.get()))
        })
        .into()
    }

    /// A row of the DM home that takes part in dragging DMs: a DM's,
    /// clicked or dragged; a folder's, clicked to fold; and the heading's.
    /// What a DM dragged is over, its own row says (`dm_motion.rs`).
    pub(super) fn dm_drags(
        self,
        row: &'a SideRow,
        inset: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let dragging = self.s.dm_moving.is_some();
        match row {
            SideRow::Room(room) => {
                let id = room.id.clone();
                let drags = Drags::new(inset)
                    .click(Message::Side(Event::Select(room.id.clone())))
                    .head(dm_tall())
                    .dropped(Message::Arrange(crate::arrange::Event::Drop))
                    .busy(dragging);
                // With Ctrl held a press starts the list's selection box.
                if self.cx.modifiers.control() {
                    drags.into()
                } else {
                    drags
                        .drag(move |_| Message::Arrange(crate::arrange::Event::TakeDm(id.clone())))
                        .into()
                }
            }
            SideRow::DmFolder { id, .. } => Drags::new(inset)
                .click(Message::Side(Event::ToggleFolder(id.clone())))
                .busy(dragging)
                .into(),
            SideRow::DmHeading => Drags::new(inset).busy(dragging).into(),
            _ => inset,
        }
    }
}

/// What DMs dragged onto `target` become.
pub fn drop_dms(app: &mut App, rooms: Vec<String>, target: DmTarget) -> Task<Message> {
    let state = app.client.state();
    let mut actions = Vec::new();
    let mut named = false;
    match target {
        // The muted and quiet ones are worked out, not put there.
        DmTarget::Folder(folder) if folder == crate::quiet_chats::FOLDER => return Task::none(),
        DmTarget::Folder(folder) => actions.push(Action::DmFolder(DmFolderChange::Add {
            rooms,
            folder: Some(folder),
        })),
        DmTarget::Room(onto) if rooms.contains(&onto) => return Task::none(),
        DmTarget::Room(onto) => {
            if let Some(folder) = state.dm_folder_of(&onto) {
                actions.push(Action::DmFolder(DmFolderChange::Add {
                    rooms,
                    folder: Some(folder.id.clone()),
                }));
            } else if state.pinned.contains(&onto) {
                actions.extend(
                    rooms
                        .into_iter()
                        .map(|room| Action::Pin { room, pinned: true }),
                );
            } else {
                // As servers dropped on each other: a new folder of both.
                let mut both = vec![onto];
                both.extend(rooms);
                actions.push(Action::DmFolder(DmFolderChange::Add {
                    rooms: both,
                    folder: None,
                }));
                named = true;
            }
        }
        DmTarget::Loose => {
            for room in rooms.iter().filter(|room| state.pinned.contains(room)) {
                actions.push(Action::Pin {
                    room: room.clone(),
                    pinned: false,
                });
            }
            actions.push(Action::DmFolder(DmFolderChange::Remove(rooms)));
        }
    }
    finish(app, actions, named)
}

/// Carries out `actions`, keeps what they changed in `layout.json`, ends
/// the picking, and, for a new folder, starts naming it.
fn finish(app: &mut App, actions: Vec<Action>, named: bool) -> Task<Message> {
    if named {
        keep_name(app);
    }
    // The folders there were, by id: a DM moved out can empty one, so
    // the count alone can stay the same as a folder is made.
    let before: Vec<String> = if named {
        app.client
            .state()
            .dm_folders
            .iter()
            .map(|folder| folder.id.clone())
            .collect()
    } else {
        Vec::new()
    };
    for action in actions {
        app.client.dispatch(action);
    }
    app.sidebar.dm_picked.clear();
    crate::person_menu::keep_pins(app);
    let made = app
        .client
        .state()
        .dm_folders
        .iter()
        .find(|folder| !before.contains(&folder.id));
    let task = match made {
        Some(folder) if named => {
            app.sidebar.renaming = Some((folder.id.clone(), String::new()));
            operation::focus(RENAME)
        }
        _ => Task::none(),
    };
    Task::batch([app.sync(), task])
}

/// A DM's or a folder's menu row about folders: a new folder for the DM,
/// the DM out of its folder, a folder renamed in place, or deleted.
pub fn choose(app: &mut App, place: String, choice: MenuChoice) -> Task<Message> {
    let action = match choice {
        MenuChoice::NewDmFolder => {
            let add = Action::DmFolder(DmFolderChange::Add {
                rooms: vec![place],
                folder: None,
            });
            return finish(app, vec![add], true);
        }
        MenuChoice::RemoveFromDmFolder => Action::DmFolder(DmFolderChange::Remove(vec![place])),
        MenuChoice::DeleteDmFolder => Action::DmFolder(DmFolderChange::Delete(place)),
        MenuChoice::RenameDmFolder => {
            keep_name(app);
            let name = app
                .client
                .state()
                .dm_folders
                .iter()
                .find(|folder| folder.id == place)
                .map(|folder| folder.name.clone())
                .unwrap_or_default();
            app.sidebar.renaming = Some((place, name));
            return Task::batch([app.sync(), operation::focus(RENAME)]);
        }
        _ => return Task::none(),
    };
    finish(app, vec![action], false)
}

/// Ends the naming of a folder, or of one of the Favorites' categories,
/// keeping what's typed, as Enter does: going to a conversation or another
/// place, or naming another, doesn't lose it. A new category given no name
/// isn't made.
pub fn keep_name(app: &mut App) {
    let Some((place, name)) = app.sidebar.renaming.take() else {
        return;
    };
    app.lists_shown = None;
    if favorites::is_category(&place) {
        favorites::name(app, place, name);
        return;
    }
    app.client
        .dispatch(Action::DmFolder(DmFolderChange::Rename {
            folder: place,
            name,
        }));
    crate::person_menu::keep_pins(app);
}

/// What's done to the folders from the sidebar, and to the Favorites'
/// categories named as they are: a folder folded or opened, a name typed,
/// kept, or let go of.
pub fn update(app: &mut App, event: &Event) -> Option<Task<Message>> {
    match event {
        Event::ToggleFolder(folder) if folder == crate::quiet_chats::FOLDER => {
            return Some(crate::quiet_chats::toggle(app));
        }
        Event::ToggleFolder(folder) => {
            app.client
                .dispatch(Action::DmFolder(DmFolderChange::Toggle(folder.clone())));
            crate::person_menu::keep_pins(app);
        }
        Event::FolderName(typed) => {
            if let Some((_, name)) = &mut app.sidebar.renaming {
                typed.clone_into(name);
            }
            return Some(Task::none());
        }
        Event::FolderRenamed => {
            keep_name(app);
            return Some(Task::batch([app.sync(), operation::focus(NOBODY)]));
        }
        Event::FolderNameLeft => {
            return Some(app.leave_name().unwrap_or_else(Task::none));
        }
        _ => return None,
    }
    Some(app.sync())
}

impl App {
    /// Escape while a folder or a category is named: the field goes and the
    /// name stays as it was. None while none is.
    pub fn leave_name(&mut self) -> Option<Task<Message>> {
        self.sidebar.renaming.take()?;
        // A category being made has a row only while it's named.
        self.lists_shown = None;
        Some(self.sync())
    }
}

/// A click on a DM: with Ctrl, picks it or lets it go; without, the
/// picking ends. Whether the click picked.
pub fn click(app: &mut App, room: &str) -> bool {
    let state = app.client.state();
    let dm = state.navigation == backcord_core::application::Navigation::DirectMessages
        && state
            .rooms
            .iter()
            .any(|listed| listed.id == room && listed.direct);
    if dm && app.modifiers.control() {
        let picked = &mut app.sidebar.dm_picked;
        match picked.iter().position(|id| id == room) {
            Some(at) => {
                picked.remove(at);
            }
            None => picked.push(room.to_owned()),
        }
        return true;
    }
    app.sidebar.dm_picked.clear();
    false
}

/// A right click on a DM: on one of several picked, their menu; on any
/// other, the picking ends.
pub fn open_if_picked(app: &mut App, room: &str, at: Point) -> Option<Task<Message>> {
    let picked = &app.sidebar.dm_picked;
    if picked.len() >= 2 && picked.iter().any(|id| id == room) {
        return Some(open_menu(app, at));
    }
    app.sidebar.dm_picked.clear();
    None
}

/// The menu of the DMs picked: how many, then Mark as read, Pin, Unpin,
/// New folder and Remove from folder, as they fit.
fn open_menu(app: &mut App, at: Point) -> Task<Message> {
    let state = app.client.state();
    let picked = &app.sidebar.dm_picked;
    let listed = |room: &String| state.rooms.iter().find(|listed| listed.id == *room);
    let unread = picked
        .iter()
        .filter_map(listed)
        .any(|room| room.unread > 0 || room.mentions > 0 || room.behind);
    let pinned = picked
        .iter()
        .filter(|room| state.pinned.contains(room))
        .count();
    let foldered = picked.iter().any(|room| state.dm_folder_of(room).is_some());
    let mut choices = Vec::new();
    if unread {
        choices.push(MenuChoice::MarkRead);
    }
    if pinned < picked.len() {
        choices.push(MenuChoice::Pin);
    }
    if pinned > 0 {
        choices.push(MenuChoice::Unpin);
    }
    choices.push(MenuChoice::NewDmFolder);
    if foldered {
        choices.push(MenuChoice::RemoveFromDmFolder);
    }
    let mut rows = vec![MenuRow {
        disabled: true,
        ..MenuRow::plain(
            MenuAct::DmPicked(MenuChoice::CopyId),
            backcord_iced_kit::i18n::t(format!("{} conversations picked", picked.len())),
        )
    }];
    rows.extend(
        choices
            .into_iter()
            .enumerate()
            .map(|(index, choice)| MenuRow {
                icon: Some(crate::place_menus::icon(choice)),
                separated: index == 0,
                ..MenuRow::plain(MenuAct::DmPicked(choice), crate::place_menus::label(choice))
            }),
    );
    app.win.menu = Some(Menu::new(at, rows).width(crate::menus::FIELD_WIDTH));
    operation::focus(NOBODY)
}

/// A row of the picked DMs' menu: it acts on each, then the picking ends.
pub fn choose_picked(app: &mut App, choice: MenuChoice) -> Task<Message> {
    let picked = std::mem::take(&mut app.sidebar.dm_picked);
    let actions: Vec<Action> = match choice {
        MenuChoice::MarkRead => picked.into_iter().map(Action::MarkRead).collect(),
        MenuChoice::Pin | MenuChoice::Unpin => {
            let pinned = choice == MenuChoice::Pin;
            let state = app.client.state();
            picked
                .into_iter()
                .filter(|room| state.pinned.contains(room) != pinned)
                .map(|room| Action::Pin { room, pinned })
                .collect()
        }
        MenuChoice::NewDmFolder => {
            let add = Action::DmFolder(DmFolderChange::Add {
                rooms: picked,
                folder: None,
            });
            return finish(app, vec![add], true);
        }
        MenuChoice::RemoveFromDmFolder => vec![Action::DmFolder(DmFolderChange::Remove(picked))],
        _ => return Task::none(),
    };
    finish(app, actions, false)
}

/// The DMs picked that are still listed; the rest are let go.
pub fn keep_listed(app: &mut App) {
    if app.sidebar.dm_picked.is_empty() {
        return;
    }
    let rows = &app.sidebar.rows;
    app.sidebar.dm_picked.retain(|room| {
        rows.iter()
            .any(|row| matches!(row, SideRow::Room(listed) if listed.id == *room))
    });
}
