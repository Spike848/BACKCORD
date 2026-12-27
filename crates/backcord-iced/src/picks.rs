//! Several people picked with Ctrl and a click, in a voice channel's list
//! or the member list: their rows lit, and one menu, a right click on any
//! of them, acting on them all, as the core's `picks.rs` offers.

use backcord_core::application::{Action, MenuChoice, PersonAsk, Picked};
use iced::{Point, Task, widget::operation};

use crate::{
    app::{App, Message, NOBODY},
    controls::Check,
    menus::{Menu, MenuAct, MenuRow},
};

/// Whether `user` is picked.
pub fn picked(state: &backcord_core::application::AppState, user: &str) -> bool {
    state.picked.iter().any(|pick| pick.user == user)
}

/// A click on someone's row in `place`: with Ctrl, picks them or lets them
/// go; without, ends any picking, and the click does what it does.
pub fn click(app: &mut App, place: Option<String>, user: &str) -> Option<Task<Message>> {
    if app.modifiers.control()
        && let Some(place) = place
    {
        app.client.dispatch(Action::Pick {
            place,
            user: user.to_owned(),
        });
        return Some(app.sync());
    }
    if !app.client.state().picked.is_empty() {
        app.client.dispatch(Action::ClearPicks);
    }
    None
}

/// A right click on someone: on one of several picked, the menu of them
/// all; on anyone else, the picking ends and their own menu opens.
pub fn open_if_picked(app: &mut App, user: &str, at: Point) -> Option<Task<Message>> {
    let state = app.client.state();
    if state.picked.len() >= 2 && picked(state, user) {
        return Some(open_menu(app, at));
    }
    if !state.picked.is_empty() {
        app.client.dispatch(Action::ClearPicks);
    }
    None
}

/// The menu of everyone picked: how many, then what acts on them all, a
/// checkbox ticked when it's on for every one.
fn open_menu(app: &mut App, at: Point) -> Task<Message> {
    let core = &app.client.app;
    let state = app.client.state();
    let count = state.picked.len();
    let all = |on: &dyn Fn(&str, &str) -> bool| {
        state.picked.iter().all(|pick| on(&pick.place, &pick.user))
    };
    let mut rows = vec![MenuRow {
        disabled: true,
        ..MenuRow::plain(
            MenuAct::Picked(MenuChoice::CopyId),
            backcord_iced_kit::i18n::t(format!("{count} people picked")),
        )
    }];
    let mut group = None;
    for choice in core.picked_choices() {
        let ticked = match choice {
            MenuChoice::LocalMute => Some(all(&|_, user| backcord_core::volume::muted(user))),
            MenuChoice::SoundboardMute => Some(all(&|_, user| {
                backcord_core::volume::soundboard_muted(user)
            })),
            MenuChoice::BypassEffects => Some(all(&|_, user| {
                backcord_core::volume::effects_bypassed(user)
            })),
            MenuChoice::ServerMute => Some(all(&|place, user| {
                core.voice_person(place, user)
                    .is_some_and(|person| person.server_muted)
            })),
            MenuChoice::ServerDeafen => Some(all(&|place, user| {
                core.voice_person(place, user)
                    .is_some_and(|person| person.server_deafened)
            })),
            _ => None,
        };
        let starts = crate::place_menus::group_of(choice);
        let separated = group.replace(starts).is_some_and(|last| last != starts) || rows.len() == 1;
        // A friend request or an unfriending says how many it's for.
        let label = match choice {
            MenuChoice::AddFriend | MenuChoice::Unfriend => format!(
                "{} ({})",
                crate::place_menus::label(choice),
                core.picked_with(choice).len()
            ),
            _ => crate::place_menus::label(choice).to_string(),
        };
        let mut row = MenuRow {
            icon: Some(crate::place_menus::icon(choice)),
            danger: crate::person_menu::danger(choice),
            separated,
            check: ticked.map_or(Check::None, Check::Box),
            ..MenuRow::plain(MenuAct::Picked(choice), label)
        };
        if choice == MenuChoice::MoveTo {
            row.submenu = core
                .picked_move_targets()
                .into_iter()
                .map(|(room, name)| MenuRow::plain(MenuAct::MovePicked, name).key(room))
                .collect();
        }
        rows.push(row);
    }
    app.win.menu = Some(Menu {
        location: crate::person_menu::CONTEXT_MENU,
        ..Menu::new(at, rows).width(crate::menus::FIELD_WIDTH)
    });
    operation::focus(NOBODY)
}

/// A row of the menu of everyone picked: a checkbox's new state goes to
/// each, a timeout, a kick, a ban, an unfriending or a block asks once for
/// all, and the rest act on each as their own menus would. Anything but a
/// checkbox ends the picking.
pub fn choose(app: &mut App, choice: MenuChoice, ticked: Option<bool>) -> Task<Message> {
    let picked = app.client.state().picked.clone();
    let ask = match choice {
        MenuChoice::Timeout => Some(PersonAsk::Timeout),
        MenuChoice::Kick => Some(PersonAsk::Kick),
        MenuChoice::Ban => Some(PersonAsk::Ban),
        MenuChoice::Unfriend => Some(PersonAsk::Unfriend),
        MenuChoice::Block => Some(PersonAsk::Block),
        _ => None,
    };
    if let Some(ask) = ask {
        app.client.dispatch(Action::AskPicked(ask));
        let focus = app.person.focus(app.client.state());
        return Task::batch([app.sync(), focus]);
    }
    let checkbox = matches!(
        choice,
        MenuChoice::LocalMute
            | MenuChoice::SoundboardMute
            | MenuChoice::BypassEffects
            | MenuChoice::ServerMute
            | MenuChoice::ServerDeafen
    );
    // A friend request goes only to those who aren't friends yet, nor
    // asked already.
    let picked = if choice == MenuChoice::AddFriend {
        app.client.app.picked_with(MenuChoice::AddFriend)
    } else {
        picked
    };
    let mut tasks = Vec::new();
    // Discord gets their changes one at a time, paced, so none is lost.
    app.client.begin_paced();
    for pick in picked {
        tasks.push(match choice {
            _ if checkbox || choice == MenuChoice::Disconnect => {
                crate::call::popups::person::choose_voice(
                    app, pick.place, pick.user, choice, ticked,
                )
            }
            MenuChoice::RemoveTimeout => {
                app.client.dispatch(Action::ChangeMember {
                    place: pick.place,
                    user: pick.user,
                    change: backcord_core::chat::MemberChange::Timeout {
                        until_ms: None,
                        reason: String::new(),
                    },
                });
                Task::none()
            }
            _ => crate::person_menu::choose_person(
                app,
                pick.user,
                crate::person_menu::CONTEXT_MENU,
                choice,
                None,
            ),
        });
    }
    app.client.end_paced();
    if !checkbox {
        app.client.dispatch(Action::ClearPicks);
    }
    tasks.push(app.sync());
    Task::batch(tasks)
}

/// Everyone picked moved to the voice channel `to`, then the picking ends.
pub fn move_picked(app: &mut App, to: &str) -> Task<Message> {
    let picked = app.client.state().picked.clone();
    move_people(app, &picked, to)
}

/// `people` moved to the voice channel `to`, wherever each is now; a notice
/// names those who may not go. Then the picking ends.
pub fn move_people(app: &mut App, people: &[Picked], to: &str) -> Task<Message> {
    let going = app.client.app.move_group(people, to);
    app.client.dispatch(Action::GroupMove(going.refused));
    // As one job, so Discord moves every one.
    app.client.begin_paced();
    for action in going.moves {
        app.client.dispatch(action);
    }
    app.client.end_paced();
    app.client.dispatch(Action::ClearPicks);
    app.sync()
}
