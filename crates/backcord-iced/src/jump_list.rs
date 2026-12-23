//! The menu of BACKCORD's taskbar button on Windows, its jump list: the
//! conversations opened last this session, filled up with the latest DMs,
//! then Mute, Deafen and the statuses. `src/jump_list.rs` hands it to
//! Windows. Windows shows it whoever sits at the computer, so it names no
//! conversation while App Lock is on, while streaming under Stream Proof,
//! or with the setting off. docs/tray.md describes it.

use backcord_core::{application::AppState, discord};
use backcord_iced_kit::i18n::{self, tr};

use crate::{
    app::App,
    desktop::{self, JumpList, JumpRow, TrayStatus},
};

/// The most places listed; Windows shows ten rows of an app's at most.
const PLACES: usize = 6;

/// What the list was last made from.
#[derive(PartialEq)]
pub struct Made {
    places: Vec<String>,
    language: i18n::Language,
}

/// A conversation by its name, and its server's when it's in one.
pub fn place(state: &AppState, id: &str) -> Option<(String, Option<String>)> {
    let room = state.rooms.iter().find(|room| room.id == id)?;
    Some(if room.direct {
        (room.name.clone(), None)
    } else {
        (
            format!("#{}", room.name),
            state.server_of(id).map(|server| server.name.clone()),
        )
    })
}

/// After each change: the list made again once its conversations are others,
/// the language changed, or they're to be hidden or shown. An account's
/// window of its own leaves the taskbar's menu to the main one.
pub fn sync(app: &mut App) {
    if !cfg!(windows) || crate::chatwin::is_child() || crate::mr1::is_account_window() {
        return;
    }
    let state = app.client.state();
    let prefs = &app.layout.prefs;
    let hidden = !prefs.taskbar_places.unwrap_or(true)
        || crate::app_lock::armed(prefs)
        || app.stream_proof.active;
    // Windows keeps the last session's list until this one has places to
    // name; signed out, the account's go.
    if !hidden && !state.discord_online && (app.shell.jump.is_none() || state.discord_linked) {
        return;
    }
    let shows = !hidden && state.discord_online;
    let visited = if shows {
        state.places_used.visited()
    } else {
        &[]
    };
    let places = places(state, visited, shows);
    let language = i18n::language();
    if app
        .shell
        .jump
        .as_ref()
        .is_some_and(|made| made.places == places && made.language == language)
    {
        return;
    }
    let made = list(state, &places, visited.first().map(String::as_str));
    let places = places.into_iter().map(str::to_owned).collect();
    desktop::desktop().jump_list(made);
    app.shell.jump = Some(Made { places, language });
}

/// The conversations to list: those `visited`, the latest first, filled up
/// with the latest DMs when it `shows` any.
pub(crate) fn places<'a>(state: &'a AppState, visited: &'a [String], shows: bool) -> Vec<&'a str> {
    let mut ids: Vec<&str> = visited.iter().take(PLACES).map(String::as_str).collect();
    if shows {
        let latest: Vec<&str> = state
            .rooms
            .iter()
            .filter(|room| room.direct && !room.request && !ids.contains(&room.id.as_str()))
            .map(|room| room.id.as_str())
            .take(PLACES - ids.len())
            .collect();
        ids.extend(latest);
    }
    ids
}

/// The menu of `ids`, of which `latest` is the conversation opened last.
fn list(state: &AppState, ids: &[&str], latest: Option<&str>) -> JumpList {
    let mut opened = false;
    let places = ids
        .iter()
        .enumerate()
        .filter_map(|(index, id)| {
            // Only Discord's links open from outside.
            let (server, channel) = discord::parse_room(id)?;
            let label = match place(state, id)? {
                (name, Some(server)) => format!("{name} — {server}"),
                (name, None) => name,
            };
            opened |= index == 0 && latest == Some(*id);
            Some(JumpRow {
                label: label.chars().take(80).collect(),
                arguments: vec![
                    "--open-link".into(),
                    format!("https://discord.com/channels/{server}/{channel}"),
                ],
            })
        })
        .collect();
    let task = |label: &str, word: &str| JumpRow {
        label: label.to_owned(),
        arguments: vec!["--jump".into(), word.to_owned()],
    };
    let mut tasks = vec![
        task(tr("Mute or unmute"), "mute"),
        task(tr("Deafen or undeafen"), "deafen"),
        JumpRow::default(),
    ];
    tasks.extend(TrayStatus::ALL.map(|status| task(status.label(), status.key())));
    JumpList {
        heading: tr("Recent").to_owned(),
        places,
        opened,
        tasks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tasks_are_words_a_later_start_takes_and_no_place_is_named_unasked() {
        let list = list(&AppState::default(), &["gone"], Some("gone"));
        assert!(list.places.is_empty(), "a conversation gone is left out");
        assert!(!list.opened);
        let words: Vec<&JumpRow> = list
            .tasks
            .iter()
            .filter(|row| !row.arguments.is_empty())
            .collect();
        assert_eq!(words.len(), 6);
        for row in words {
            assert_eq!(row.arguments[0], "--jump");
            assert!(desktop::jump_choice(&row.arguments[1]).is_some());
        }
        assert!(desktop::jump_choice("quit").is_none());
    }
}
