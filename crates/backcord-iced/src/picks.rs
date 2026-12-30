//! Several people picked with Ctrl and a click, in a voice channel's list
//! or the member list, or many at once: Shift and a click picks everyone in
//! voice listed between the last picked and that one, and a voice channel's
//! menu, for its moderators, everyone in it. Their rows lit, and one menu,
//! a right click on any of them, acting on them all, as the core's
//! `picks.rs` offers.

use std::collections::HashMap;

use backcord_core::{
    application::{Action, GroupMove, MenuChoice, PersonAsk, Picked},
    chat::VoicePerson,
};
use iced::{Point, Task, widget::operation};

use crate::{
    app::{App, Message, NOBODY},
    controls::Check,
    menus::{Menu, MenuAct, MenuRow},
    pictures::Icon,
    sidebar::{Room, SideRow},
};

/// Whether `user` is picked.
pub fn picked(state: &backcord_core::application::AppState, user: &str) -> bool {
    state.picked.has(user)
}

/// The people under a voice channel's row, as it lists them: in the call
/// this account is in, in the call's order (`sidebar/channels.rs`).
pub fn listed<'a>(
    voice: &backcord_core::voice::State,
    room: &'a Room,
) -> Vec<&'a backcord_core::chat::VoicePerson> {
    let mut people: Vec<_> = room.people.iter().collect();
    if voice.active() && voice.room.as_deref() == Some(room.id.as_str()) {
        let mut places: HashMap<&str, usize> = HashMap::new();
        for (place, live) in voice.participants.iter().enumerate() {
            places.entry(live.person.as_str()).or_insert(place);
            places.entry(live.id.as_str()).or_insert(place);
        }
        people.sort_by_key(|person| {
            places
                .get(person.id.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
    }
    people
}

/// Those picked, with everyone the sidebar lists in voice from the last of
/// them to `user` in `place`, whichever channels they're in; with nobody
/// picked, `user` alone. None where the sidebar doesn't list them.
fn range(app: &App, place: &str, user: &str) -> Option<Vec<Picked>> {
    let state = app.client.state();
    let people: Vec<(&str, &str)> = app
        .sidebar
        .rows
        .iter()
        .filter_map(|row| match row {
            SideRow::Room(room) if !room.direct => Some(room),
            _ => None,
        })
        .flat_map(|room| {
            listed(&state.voice, room)
                .into_iter()
                .map(move |person| (room.id.as_str(), person.id.as_str()))
        })
        .collect();
    let to = people.iter().position(|one| *one == (place, user))?;
    let from = state
        .picked
        .last()
        .and_then(|last| people.iter().position(|(_, user)| *user == last.user))
        .unwrap_or(to);
    let picked = |(place, user): &(&str, &str)| Picked {
        place: (*place).to_owned(),
        user: (*user).to_owned(),
    };
    let mut all = state.picked.to_vec();
    all.extend(people[from.min(to)..=from.max(to)].iter().map(picked));
    // This one last, whichever way the range went: the next starts from it.
    all.retain(|pick| pick.user != user);
    all.push(picked(&people[to]));
    Some(all)
}

/// A click on someone's row in `place`: with Ctrl, picks them or lets them
/// go; with Shift, in voice, picks everyone up to them; without, ends any
/// picking, and the click does what it does.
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
    if app.modifiers.shift()
        && let Some(picks) = place.and_then(|place| range(app, &place, user))
    {
        app.client.dispatch(Action::PickThese(picks));
        return Some(app.sync());
    }
    if !app.client.state().picked.is_empty() {
        app.client.dispatch(Action::ClearPicks);
    }
    None
}

/// Pick everyone here, in the menu of the voice channel `room`, for who
/// may mute, deafen or move people there: none while nobody else is in it.
pub fn here_row(core: &backcord_core::application::Application, room: &str) -> Option<MenuRow> {
    use backcord_core::chat::Permission;
    let moderates = [
        Permission::MoveMembers,
        Permission::MuteMembers,
        Permission::DeafenMembers,
    ]
    .into_iter()
    .any(|permission| core.may(room, permission));
    let someone = !crate::mod_tools::people_in(core, room, 1, |_| true).is_empty();
    (moderates && someone).then(|| MenuRow {
        separated: true,
        ..MenuRow::new(
            MenuAct::PickHere,
            backcord_iced_kit::i18n::tr("Pick everyone here"),
            Icon::Users,
        )
        .key(room)
    })
}

/// Move People, in the menu of the voice channel `room` and in that of
/// several picked, for who may move members there (`crowd.rs`).
pub fn crowd_row(core: &backcord_core::application::Application, room: &str) -> Option<MenuRow> {
    core.moves_people(room).then(|| {
        MenuRow::new(
            MenuAct::MoveCrowd,
            backcord_iced_kit::i18n::tr("Move people…"),
            Icon::Users,
        )
        .key(room)
    })
}

/// Everyone else in the voice channel `room` picked, along with those
/// picked already. This account isn't: a menu of several offers only what
/// suits them all, and it can't be muted or moved as they are.
pub fn pick_here(app: &mut App, room: &str) -> Task<Message> {
    let core = &app.client.app;
    let mut picks = core.state.picked.to_vec();
    picks.extend(
        crate::mod_tools::people_in(core, room, usize::MAX, |_| true)
            .into_iter()
            .map(|user| Picked {
                place: room.to_owned(),
                user,
            }),
    );
    app.client.dispatch(Action::PickThese(picks));
    app.sync()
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
    let all = |on: &dyn Fn(&str) -> bool| state.picked.iter().all(|pick| on(&pick.user));
    // Those in voice, wherever each is now.
    let there = core.in_voice(&state.picked);
    // One on its way ticks before Discord says it back.
    let asked = |deafen, said: fn(&VoicePerson) -> bool| {
        !there.is_empty()
            && there.iter().all(|(pick, person)| {
                state
                    .asked_voice
                    .of(&pick.place, &pick.user, deafen)
                    .unwrap_or_else(|| said(person))
            })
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
            MenuChoice::LocalMute => Some(all(&backcord_core::volume::muted)),
            MenuChoice::SoundboardMute => Some(all(&backcord_core::volume::soundboard_muted)),
            MenuChoice::BypassEffects => Some(all(&backcord_core::volume::effects_bypassed)),
            MenuChoice::ServerMute => Some(asked(false, |person| person.server_muted)),
            MenuChoice::ServerDeafen => Some(asked(true, |person| person.server_deafened)),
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
    // Those in voice each to a channel of their own.
    if there.len() > 1 {
        rows.extend(crowd_row(core, &there[0].0.place));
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
    let picked = app.client.state().picked.to_vec();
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
    let mut picked = if choice == MenuChoice::AddFriend {
        app.client.app.picked_with(MenuChoice::AddFriend)
    } else {
        picked
    };
    // Who went to another voice channel since they were picked is there now.
    let now: HashMap<String, String> = app
        .client
        .app
        .in_voice(&picked)
        .into_iter()
        .map(|(now, _)| (now.user, now.place))
        .collect();
    for pick in &mut picked {
        if let Some(place) = now.get(&pick.user) {
            pick.place.clone_from(place);
        }
    }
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
    let picked = app.client.state().picked.to_vec();
    move_people(app, &picked, to)
}

/// `people` moved to the voice channel `to`, wherever each is now; a notice
/// names those who may not go. Then the picking ends. With Preview Group Moves
/// on, it's asked first.
pub fn move_people(app: &mut App, people: &[Picked], to: &str) -> Task<Message> {
    if crate::crowd::asks(app, people, to, crate::crowd::Then::ClearPicks) {
        return app.sync();
    }
    send(app, people, to);
    app.client.dispatch(Action::ClearPicks);
    app.sync()
}

/// Has `people` moved to the voice channel `to`, whoever is picked.
pub fn send(app: &mut App, people: &[Picked], to: &str) {
    let going = app.client.app.move_group(people, to);
    let all = Action::MovePeople {
        people: people.to_vec(),
        to: to.to_owned(),
    };
    go_together(app, going, all);
}

/// Has each of `people` moved to the voice channel beside them.
pub fn send_each(app: &mut App, people: &[(Picked, String)]) {
    let going = app.client.app.move_each(people);
    go_together(app, going, Action::MoveEach(people.to_vec()));
}

fn go_together(app: &mut App, going: GroupMove, all: Action) {
    app.client.dispatch(Action::GroupMove(going.refused));
    // As one job, so Discord moves every one, asked for at once however
    // many they are; this account joins by itself, and henchmen too.
    app.client.begin_paced();
    for action in going.moves {
        if !matches!(action, Action::ChangeMember { .. }) {
            app.client.dispatch(action);
        }
    }
    app.client.dispatch(all);
    app.client.end_paced();
}
