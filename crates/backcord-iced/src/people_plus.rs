//! The people plug-ins' parts in the window (`settings/pages/people_plus.rs`
//! has their switches): the menus' local looks and their dialogs, Message
//! Listening Cover's album cover, Friend Tags' places in the quick
//! switcher, and Server Profiles Toolbox's buttons in the profile editor.

use std::sync::{Mutex, PoisonError};

use backcord_core::{
    application::{Action, AppState, ProfileText},
    backcord_discord::people_plus as plus,
    chat::{ActivityKind, ProfilePicture},
    people_plus::LocalLook,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{Space, column, container, row, tooltip},
};

use crate::{app::Message, controls, ctx::Ctx, style::rounded, widgets::Pic};

/// A local look's row in people's menus.
pub fn menu_label(look: LocalLook) -> &'static str {
    tr(match look {
        LocalLook::Avatar => "Local avatar",
        LocalLook::Banner => "Local banner",
        LocalLook::Disguise => "Disguise",
        LocalLook::Tags => "Friend tags",
        LocalLook::Birthday => "Birthday",
    })
}

/// A local look's dialog for `name`: its title, what it does, its field's
/// name and its button, as the person dialog takes them.
pub fn prompt(look: LocalLook, name: &str) -> (String, String, &'static str, &'static str, bool) {
    let (title, text, field) = match look {
        LocalLook::Avatar => (
            t(format!("Local avatar for {name}")),
            tr(
                "A link to a picture (https://…, a GIF moves), shown as their avatar everywhere in BACKCORD, only to you. Leave it empty to remove it.",
            ),
            tr("Picture link"),
        ),
        LocalLook::Banner => (
            t(format!("Local banner for {name}")),
            tr(
                "A link to a picture (https://…), shown as their profile's banner, only to you. Leave it empty to remove it.",
            ),
            tr("Picture link"),
        ),
        LocalLook::Disguise => (
            t(format!("Disguise {name}")),
            tr(
                "The user ID of the person they should look like: their name and avatar show in place of theirs, only to you. Leave it empty to remove it.",
            ),
            tr("User ID"),
        ),
        LocalLook::Tags => (
            t(format!("Friend tags for {name}")),
            tr(
                "Your own tags, separated by commas, such as school, gaming. In the quick switcher, & and a tag finds everyone with it. Leave it empty to remove them.",
            ),
            tr("Tags"),
        ),
        LocalLook::Birthday => (
            t(format!("Birthday of {name}")),
            tr(
                "The day, then the month, and the year if you know it: 04/05 or 04/05/1998. Kept only on this PC: Discord isn't told. Leave it empty to remove it.",
            ),
            tr("DD/MM/YYYY"),
        ),
    };
    (title, text.to_owned(), field, tr("Save"), false)
}

/// Message Listening Cover: the cover of what `user` listens to on
/// Spotify now, smaller, and the song and artist; none while they don't.
pub fn listening_cover(state: &AppState, user: &str) -> Option<(String, String)> {
    let activities = state
        .friends
        .iter()
        .find(|friend| friend.id == user)
        .map(|friend| friend.activities.clone())
        .or_else(|| state.person(user).map(|member| member.activities))?;
    let song = activities.iter().find(|activity| {
        activity.kind == ActivityKind::Listening
            && activity
                .large_image
                .as_deref()
                .is_some_and(|picture| picture.starts_with("https://i.scdn.co/"))
    })?;
    let picture = song.large_image.as_deref()?;
    let cover = backcord_core::backcord_discord::activity::small_picture(picture).into_owned();
    Some((
        cover,
        song_words(song.details.as_deref(), song.state.as_deref(), &song.name),
    ))
}

/// What a song's cover says under the pointer: the song and its artist.
fn song_words(song: Option<&str>, artist: Option<&str>, app: &str) -> String {
    match (song, artist) {
        (Some(song), Some(artist)) => t(format!("Listening to {song} by {artist}")),
        (Some(song), None) => t(format!("Listening to {song}")),
        _ => t(format!("Listening to {app}")),
    }
}

/// The cover by an author's name, `size` pixels square, with the song
/// under the pointer; a faint square until it comes.
pub fn cover<'a>(ctx: Ctx<'a>, url: &'a str, words: &'a str, size: f32) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let side = size.round() as u32;
    let picture: Element<'a, Message> = match ctx.sharp_picture(url, side, true) {
        Some(picture) => Pic::square(picture, size).radius(3.0).into(),
        None => {
            let ground = theme.raised;
            container(Space::new())
                .width(size)
                .height(size)
                .style(move |_| rounded(ground, 3))
                .into()
        }
    };
    tooltip(picture, controls::tip(theme, words), tooltip::Position::Top)
        .gap(6)
        .into()
}

/// Friend Tags: the people with a tag starting with `query`, as the quick
/// switcher lists them: their DM where there is one, else them.
pub fn tag_places(state: &AppState, query: &str) -> Vec<crate::switcher::Found> {
    plus::tagged(query)
        .into_iter()
        .map(|(user, tags)| {
            let friend = state.friends.iter().find(|friend| friend.id == user);
            let room = state
                .rooms
                .iter()
                .find(|room| room.direct && room.person.as_deref() == Some(user.as_str()));
            let name = friend
                .map(|friend| friend.name.clone())
                .or_else(|| room.map(|room| room.name.clone()))
                .or_else(|| state.person(&user).map(|member| member.name))
                .unwrap_or_else(|| user.clone());
            let avatar = friend
                .and_then(|friend| friend.avatar.clone())
                .or_else(|| room.and_then(|room| room.avatar.clone()));
            crate::switcher::Found {
                id: match room {
                    Some(room) => room.id.clone(),
                    None => format!("{}{user}", backcord_core::application::SWITCHER_PERSON),
                },
                name,
                place: tr("Friend tags").to_owned(),
                unread: room.is_some_and(|room| room.unread > 0 && !room.muted),
                mentions: room.map_or(0, |room| room.mentions),
                face: crate::switcher::Face::Avatar(avatar),
                detail: tags
                    .iter()
                    .map(|tag| format!("&{tag}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                tag: None,
                heading: None,
                marks: Vec::new(),
                join: None,
                run: None,
            }
        })
        .collect()
}

/// Server Profiles Toolbox's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Copy,
    Paste,
    /// Back to the main profile's: a server's nickname, pronouns, bio,
    /// avatar and banner go.
    Reset,
}

/// What Copy Profile took: the name, pronouns and bio.
static COPIED: Mutex<Option<[String; 3]>> = Mutex::new(None);

fn copied() -> Option<[String; 3]> {
    COPIED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Server Profiles Toolbox's section in the profile editor: its heading,
/// then Copy Profile, Paste Profile once one is copied, and in a server's
/// profile Reset Server Profile.
pub fn toolbox<'a>(
    ctx: Ctx<'a>,
    main: bool,
    heading: Element<'a, Message>,
    pressed: impl Fn(Tool) -> Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let button = |label: &'static str, kind: controls::Kind, tool: Tool| {
        Element::from(controls::action(
            theme,
            tr(label),
            kind,
            Some(pressed(tool)),
        ))
    };
    let mut buttons = row![button("Copy Profile", controls::Kind::Plain, Tool::Copy)].spacing(8);
    if copied().is_some() {
        buttons = buttons.push(button("Paste Profile", controls::Kind::Plain, Tool::Paste));
    }
    if !main {
        buttons = buttons.push(button(
            "Reset Server Profile",
            controls::Kind::Danger,
            Tool::Reset,
        ));
    }
    column![heading, buttons.wrap()].spacing(6).into()
}

/// Does what a toolbox button says to the profile being edited.
pub fn use_tool(tool: Tool, cx: &mut crate::ctx::Cx<'_>) {
    let Some(core) = cx.state().profile_editor.as_ref() else {
        return;
    };
    let main = core.main();
    let fields: Vec<(ProfileText, String)> = match tool {
        Tool::Copy => {
            *COPIED.lock().unwrap_or_else(PoisonError::into_inner) =
                Some([core.name.clone(), core.pronouns.clone(), core.bio.clone()]);
            return;
        }
        Tool::Paste => {
            let Some([name, pronouns, bio]) = copied() else {
                return;
            };
            vec![
                (ProfileText::Name, name),
                (ProfileText::Pronouns, pronouns),
                (ProfileText::Bio, bio),
            ]
        }
        Tool::Reset if !main => vec![
            (ProfileText::Name, String::new()),
            (ProfileText::Pronouns, String::new()),
            (ProfileText::Bio, String::new()),
        ],
        Tool::Reset => return,
    };
    for (field, text) in fields {
        cx.dispatch(Action::WriteProfile { field, text });
    }
    if tool == Tool::Reset {
        cx.dispatch(Action::ResetProfilePicture(ProfilePicture::Avatar));
        cx.dispatch(Action::ResetProfilePicture(ProfilePicture::Banner));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_says_what_it_is_and_whose() {
        assert_eq!(
            song_words(Some("Song 2"), Some("Blur"), "Spotify"),
            "Listening to Song 2 by Blur"
        );
        assert_eq!(song_words(None, None, "Spotify"), "Listening to Spotify");
    }

    #[test]
    fn each_local_look_has_its_own_menu_row() {
        let looks = [
            LocalLook::Avatar,
            LocalLook::Banner,
            LocalLook::Disguise,
            LocalLook::Tags,
            LocalLook::Birthday,
        ];
        let mut labels: Vec<_> = looks.map(menu_label).to_vec();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), looks.len());
        for look in looks {
            let (title, _, field, _, danger) = prompt(look, "Ann");
            assert!(title.contains("Ann") && !field.is_empty() && !danger);
        }
    }
}
