//! Search on This PC, off until its switch in Settings › Chat: what the
//! messages kept on this computer have of a search, "On this PC" over them,
//! while Discord's own results are on their way and in their place when they
//! don't come. The core looks (`Action::SearchKept`) in the rooms named
//! here, and only those: a locked chat's words never show, whether Password
//! Protect locks it, Discord does, or it asks first as an age-restricted or
//! a spoiler channel; nor a message request's.

use backcord_core::{
    application::{Action, Search},
    chat::{ChatRoom, SearchHit},
    discord,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length,
    widget::{column, row, text},
};

use crate::{
    app::{App, Message},
    ctx::Ctx,
    fonts::BOLD,
    pictures::Icon,
    settings::look_plugins::locked_places,
};

/// Whether `room`'s kept messages may show in a search. Password Protect's
/// places stay out unlocked too, as do the threads of a locked channel.
fn may_show(app: &App, room: &ChatRoom) -> bool {
    if room.locked || room.request || crate::age_gate::asks(app.client.state(), room, &app.layout) {
        return false;
    }
    let prefs = &app.layout.prefs;
    if prefs.app_lock_password_hash.is_none() {
        return true;
    }
    let places = locked_places(prefs);
    !crate::look_more::locks(&places, &room.id, room.person.as_deref())
        && !room
            .parent
            .as_deref()
            .is_some_and(|parent| crate::look_more::locks(&places, parent, None))
}

/// Has the core look through what's kept for the search just started, once.
pub(super) fn ask(app: &mut App) {
    if !backcord_core::extras::search_here() {
        return;
    }
    let state = app.client.state();
    let Some(search) = state
        .search_shown()
        .filter(|search| !search.kept.asked && (search.loading || search.error.is_some()))
    else {
        return;
    };
    let server = discord::parse_server(&search.place);
    let rooms = state
        .rooms
        .iter()
        .filter(|room| match server {
            Some(server) => {
                !room.direct && discord::parse_room(&room.id).is_some_and(|(of, _)| of == server)
            }
            None => room.id == search.place,
        })
        .filter(|room| may_show(app, room))
        .map(|room| room.id.clone())
        .collect();
    app.client.dispatch(Action::SearchKept(rooms));
}

/// The results to show: Discord's, or until they come what's kept here, but
/// for a room that was locked since.
pub(super) fn hits<'a>(app: &'a App, search: &'a Search) -> Vec<&'a SearchHit> {
    if !search.shows_kept() {
        return search.results.iter().collect();
    }
    let state = app.client.state();
    search
        .kept
        .hits
        .iter()
        .filter(|hit| {
            state
                .rooms
                .iter()
                .find(|room| room.id == hit.room)
                .is_some_and(|room| may_show(app, room))
        })
        .collect()
}

/// The words the results shown highlight.
pub(super) fn words(search: &Search) -> &str {
    if search.shows_kept() {
        &search.kept.words
    } else {
        &search.words
    }
}

/// "On this PC" over the results kept here, and how many there are.
pub(super) fn heading<'a>(cx: Ctx<'a>, search: &Search, shown: usize) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let kept = &search.kept;
    let note = if kept.loading {
        tr("Looking in the messages kept on this PC…").to_owned()
    } else if shown == 0 {
        tr("Nothing in the messages kept on this PC.").to_owned()
    } else if kept.total as usize > shown {
        t(format!("The first {shown} of {} found.", kept.total))
    } else {
        tr("From the messages kept on this PC: Discord may have more.").to_owned()
    };
    column![
        row![
            cx.look.glyph(Icon::Monitor, 16, theme.muted),
            text(tr("On this PC"))
                .size(14)
                .font(BOLD)
                .color(theme.text)
                .width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        text(note).size(12).color(theme.muted).width(Length::Fill),
    ]
    .spacing(2)
    .into()
}

/// A muted word on the card of a message Discord deleted, which Message
/// Logger kept.
pub(super) fn deleted<'a>(cx: Ctx<'a>) -> Element<'a, Message> {
    text(tr("Deleted"))
        .size(12)
        .color(cx.look.theme.muted)
        .into()
}
