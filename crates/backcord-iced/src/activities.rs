//! An Activity going on in a conversation, as Discord's client shows it
//! under a voice channel and on a message that tells of it: who is in it
//! by their faces, "Anna & 3 others", and its popout's "Participants - N"
//! with how many may be in it.

use backcord_core::chat::{VoiceActivity, VoicePerson};
use backcord_iced_kit::i18n::t;
use iced::{
    Alignment, Element,
    widget::{column, row, text},
};

use crate::app::Message;

/// The faces an Activity shows; the rest are in its count.
pub const FACES: usize = 4;
/// The names its popout lists; the rest are in its heading's count.
const LISTED: usize = 8;

/// Someone in an Activity, as BACKCORD knows them.
pub struct Participant<'a> {
    pub name: &'a str,
    pub avatar: Option<&'a str>,
}

/// Those in an Activity BACKCORD knows, in Discord's order: from who is in
/// the voice channel (`people`), else from the open conversation's member
/// list when `room` is open. Anyone known by neither only counts.
pub fn participants<'a>(
    cx: crate::ctx::Ctx<'a>,
    room: &str,
    people: &'a [VoicePerson],
    activity: &'a VoiceActivity,
) -> Vec<Participant<'a>> {
    let members = match &cx.state.members {
        Some(Ok(members)) if cx.state.selected.as_deref() == Some(room) => Some(members),
        _ => None,
    };
    activity
        .users
        .iter()
        .filter_map(|user| {
            if let Some(person) = people.iter().find(|person| *person.id == **user) {
                return Some(Participant {
                    name: &person.name,
                    avatar: person.avatar.as_deref(),
                });
            }
            let member = members?.iter().find(|member| *member.id == **user)?;
            Some(Participant {
                name: &member.name,
                avatar: member.avatar.as_deref(),
            })
        })
        .collect()
}

/// Who plays, as Discord's card heads it: "Anna is playing", "Anna & 3
/// others", or "Participants - N" while nobody in it is known by name.
pub fn playing(known: &[Participant<'_>], count: usize) -> String {
    match (known.first(), count) {
        (Some(first), 1) => t(format!("{} is playing", first.name)),
        (Some(first), 2) => t(format!("{} & 1 other", first.name)),
        (Some(first), _) => t(format!("{} & {} others", first.name, count - 1)),
        (None, _) => participants_heading(count),
    }
}

/// The heading of the Activity's list of who is in it.
pub fn participants_heading(count: usize) -> String {
    t(format!("Participants - {count}"))
}

/// How many may be in one of the application's Activities, as Discord
/// says it, once it has said.
pub fn limit(application: &str) -> Option<String> {
    backcord_core::chat::application_limit(application)
        .map(|most| t(format!("Up to {most} participants")))
}

/// The first faces of those in it, `side` across, round.
pub fn faces<'a>(
    cx: crate::ctx::Ctx<'a>,
    known: &[Participant<'a>],
    side: f32,
) -> Element<'a, Message> {
    let mut faces = row![].spacing(2).align_y(Alignment::Center);
    for person in known.iter().take(FACES) {
        faces = faces.push(cx.avatar(person.avatar, person.name, side, side / 2.0, 1.0));
    }
    faces.into()
}

/// The popout over an Activity's faces: "Participants - N", the names
/// BACKCORD knows, and how many may be in it.
pub fn popout<'a>(
    cx: crate::ctx::Ctx<'a>,
    known: &[Participant<'a>],
    activity: &VoiceActivity,
) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut lines = column![
        text(participants_heading(activity.users.len()))
            .size(12)
            .font(crate::fonts::BOLD)
            .color(theme.text)
    ]
    .spacing(2);
    for person in known.iter().take(LISTED) {
        lines = lines.push(text(person.name.to_owned()).size(12).color(theme.text));
    }
    if let Some(limit) = limit(&activity.application) {
        lines = lines.push(text(limit).size(12).color(theme.muted));
    }
    iced::widget::container(lines)
        .padding([6, 8])
        .style(backcord_iced_kit::controls::tip_style(theme))
        .into()
}
