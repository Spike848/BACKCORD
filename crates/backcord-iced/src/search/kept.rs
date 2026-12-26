//! Search on This PC, off until its switch in Settings › Chat: what the
//! messages kept on this computer have of a search, "On this PC" over them,
//! while Discord's own results are on their way and in their place when they
//! don't come. The core looks (`Action::SearchKept`) in the rooms named
//! here, and only those: a locked chat's words never show, whether Password
//! Protect locks it, Discord does, or it asks first as an age-restricted or
//! a spoiler channel; nor a message request's.
//!
//! Search Inside Files, a switch of its own, adds what's in the text of files
//! BACKCORD has here already, "In files on this PC", each with the file's name
//! and the line. It goes over Discord's first page too, which never looks
//! there, and hides with the messages under Stream Proof.

use backcord_core::{
    application::{Action, Search},
    chat::{ChatMessage, ChatRoom, FileHit, SearchHit},
    discord,
    search_words::Words,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length,
    widget::{column, row, text},
};

use crate::{
    app::{App, Message},
    ctx::Ctx,
    elide::elide,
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
    let hits = search.kept.hits.iter();
    hits.filter(|hit| room_shows(app, &hit.room)).collect()
}

/// Whether what's kept of the room `id` may show now.
fn room_shows(app: &App, id: &str) -> bool {
    let mut rooms = app.client.state().rooms.iter();
    rooms
        .find(|room| room.id == id)
        .is_some_and(|room| may_show(app, room))
}

/// Search Inside Files' results, over the first page: those of rooms that
/// may show now, but for what Discord found as well.
pub(super) fn in_files<'a>(app: &'a App, search: &'a Search) -> Vec<&'a FileHit> {
    if search.page > 0
        || search.kept.files.hits.is_empty()
        || !backcord_core::extras::search_files_here()
        || app.stream_hidden()
    {
        return Vec::new();
    }
    let found = |item: &str| search.results.iter().any(|hit| hit.message.item == item);
    let files = search.kept.files.hits.iter();
    files
        .filter(|file| room_shows(app, &file.hit.room) && !found(&file.hit.message.item))
        .collect()
}

/// The file a result was found in, and its line with the words marked.
pub(super) struct InFile {
    name: String,
    line: String,
    marks: Vec<std::ops::Range<usize>>,
}

impl InFile {
    pub(super) fn of(found: &FileHit, words: &Words) -> Self {
        Self {
            name: found.name.clone(),
            line: found.line.clone(),
            marks: words.marks(&found.line),
        }
    }

    /// What shows in the line's place while a plug-in covers it: Content
    /// Warning, for its message's words or the line's own, and Mass Mention
    /// Shield, until the message is `shown` in its chat; Trigger Warning, by
    /// the file's name or link.
    fn covered(
        &self,
        prefs: &crate::layout::Prefs,
        message: &ChatMessage,
        shown: impl Fn(&str) -> bool,
        warned: impl Fn(&str) -> bool,
    ) -> Option<&'static str> {
        if !message.own && (warned(&message.body) || warned(&self.line)) && !shown("cw") {
            return Some(tr("Line hidden by Content Warning."));
        }
        if crate::mention_shield::covers(prefs, message) && !shown("shield") {
            return Some(tr("Line hidden by Mass Mention Shield."));
        }
        let file = message.attachments.iter().find(|a| a.name == self.name);
        let url = file.and_then(|file| file.url.as_deref());
        let words = prefs.trigger_words.as_deref().unwrap_or_default();
        (prefs.trigger_warning.unwrap_or(false)
            && crate::message::attachments::trigger_matches(words, &self.name, url))
        .then(|| tr("Line hidden by Trigger Warning."))
    }

    /// Under its message's card.
    pub(super) fn view<'a>(&'a self, cx: Ctx<'a>, message: &ChatMessage) -> Element<'a, Message> {
        let theme = cx.look.theme;
        let revealed = &cx.lanes.timeline.revealed;
        let covered = self.covered(
            &cx.layout.prefs,
            message,
            |cover| revealed.contains(&crate::message::cover_key(&message.item, cover)),
            backcord_core::extras::content_warned,
        );
        let mut spans: Vec<iced::advanced::text::Span<'a, &'a str>> = Vec::new();
        let mut at = 0;
        for mark in &self.marks {
            spans.push(iced::widget::span(&self.line[at..mark.start]));
            spans.push(
                iced::widget::span(&self.line[mark.clone()])
                    .background(theme.search_highlight)
                    .border(crate::style::round(2)),
            );
            at = mark.end;
        }
        spans.push(iced::widget::span(&self.line[at..]));
        let line: Element<'a, Message> = match covered {
            Some(why) => text(why).size(13).color(theme.muted).into(),
            None => crate::piece::Piece::new(spans, usize::MAX, 0, Message::Link, Message::Select)
                .size(13.0, 17.0)
                .color(theme.secondary)
                .fill()
                .starts(false)
                .into(),
        };
        column![
            row![
                cx.look.glyph(Icon::File, 14, theme.muted),
                elide(self.name.as_str()).size(12).color(theme.muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            line,
        ]
        .spacing(2)
        .padding(iced::Padding::ZERO.left(12).right(12))
        .width(Length::Fill)
        .into()
    }
}

/// The words the results shown highlight.
pub(super) fn words(search: &Search) -> &str {
    if search.shows_kept() {
        &search.kept.words
    } else {
        &search.words
    }
}

/// How many were found, not counting those of the `came` left out here, as
/// of a room locked since.
fn total(shown: usize, found: u32, came: usize) -> usize {
    shown + (found as usize).saturating_sub(came)
}

/// "On this PC" over the results kept here, and how many there are.
pub(super) fn heading<'a>(cx: Ctx<'a>, search: &Search, shown: usize) -> Element<'a, Message> {
    let kept = &search.kept;
    let total = total(shown, kept.total, kept.hits.len());
    let note = if kept.loading {
        tr("Looking in the messages kept on this PC…").to_owned()
    } else if shown == 0 {
        tr("Nothing in the messages kept on this PC.").to_owned()
    } else if total > shown {
        t(format!("The first {shown} of {total} found."))
    } else {
        tr("From the messages kept on this PC: Discord may have more.").to_owned()
    };
    titled(cx, tr("On this PC"), note)
}

/// "In files on this PC" over the results Search Inside Files shows.
pub(super) fn files_heading<'a>(
    cx: Ctx<'a>,
    search: &Search,
    shown: usize,
) -> Element<'a, Message> {
    let files = &search.kept.files;
    let total = total(shown, files.total, files.hits.len());
    let note = if total > shown {
        t(format!("The first {shown} of {total} found."))
    } else {
        tr("From the text of files BACKCORD already has here.").to_owned()
    };
    titled(cx, tr("In files on this PC"), note)
}

/// A heading over results kept here, and a note under it.
fn titled<'a>(cx: Ctx<'a>, title: &'a str, note: String) -> Element<'a, Message> {
    let theme = cx.look.theme;
    column![
        row![
            cx.look.glyph(Icon::Monitor, 16, theme.muted),
            text(title)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// "The first 2 of 3 found." told of a result of a room locked since.
    #[test]
    fn results_left_out_arent_counted() {
        assert_eq!(total(2, 3, 3), 2);
        assert_eq!(total(25, 40, 25), 40);
    }

    /// The words are given here: Content Warning's own are the whole
    /// process's, which the tests beside this one would see.
    #[test]
    fn content_warning_covers_a_files_line() {
        let prefs = crate::layout::Prefs::default();
        let file = |line: &str| InFile {
            name: "notes.txt".into(),
            line: line.into(),
            marks: Vec::new(),
        };
        let said = |body: &str, own: bool| ChatMessage {
            body: body.into(),
            own,
            ..ChatMessage::default()
        };
        let covers = |line: &str, message: &ChatMessage, shown: bool| {
            let warned = |text: &str| text.contains("gore");
            file(line)
                .covered(&prefs, message, |_| shown, warned)
                .is_some()
        };
        assert!(covers("the plan", &said("gore inside", false), false));
        assert!(covers("gore, the plan", &said("look", false), false));
        assert!(!covers("the plan", &said("look", false), false));
        assert!(!covers("gore", &said("gore", false), true), "shown there");
        assert!(!covers("gore", &said("gore", true), false), "one's own");
    }
}
