//! A server's Events dialog (`state.events_dialog`), as Discord's has it:
//! each event that hasn't ended as a card, its cover over when it is, its
//! name, what it says, where it is, who made it and how many are
//! interested, with Interested, Share and, for those who may, Edit, Start or
//! End, Cancel and Delete; who's interested; and the form that makes or
//! changes one. Everything it shows and holds is the core's.

use backcord_core::{
    application::{
        AppState, CalendarSite, EVENT_EXTERNAL, EVENT_STAGE, EVENT_STEPS, EVENT_VOICE, EventField,
        EventForm, EventsAction, EventsDialog, EventsPage, RsvpAsk, SERIES_SHOWN, occurrences,
    },
    chat::{ChatRoom, EventRepeat, MarkKind, ServerEvent},
};
use backcord_iced_kit::{
    i18n::{t, tr},
    widgets::scroll_view,
};
use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
};

use super::{Event, View, message};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    dialog::buttons,
    field::{Colors, Field},
    fonts::BOLD,
    form,
    style::rounded,
};

/// The dialog's width, and how tall its list gets before it scrolls.
const WIDTH: f32 = 520.0;
/// The RSVP picker's width, as Discord's small question.
const RSVP_WIDTH: f32 = 400.0;
const LIST_HEIGHT: f32 = 460.0;
/// A cover's size on a card: Discord's 2.5 by 1, the card's width.
const COVER_WIDTH: f32 = WIDTH - 72.0;
const COVER_HEIGHT: f32 = COVER_WIDTH / 2.5;
/// Someone's avatar in Who's interested.
const AVATAR: f32 = 32.0;
/// The form's fields' ids.
const NAME_FIELD: &str = "event-name";
/// The description's lines: their height, how many show, the room over
/// and under them.
const ABOUT_LINE: f32 = 20.0;
const ABOUT_LINES: f32 = 5.0;
const ABOUT_PAD: f32 = 8.0;

/// Which form a cover is chosen for: its server and the event it changes,
/// none for a new one.
pub type FormOf = (String, Option<String>);

/// The open form, as [`FormOf`] tells it from another.
pub(super) fn form_of(state: &AppState) -> Option<FormOf> {
    let dialog = state.events_dialog.as_ref()?;
    match &dialog.page {
        EventsPage::Form(form) => Some((dialog.server.clone(), form.editing.clone())),
        _ => None,
    }
}

/// The open form's description, empty without one.
pub(super) fn form_about(state: &AppState) -> &str {
    match state.events_dialog.as_ref().map(|dialog| &dialog.page) {
        Some(EventsPage::Form(form)) => &form.description,
        _ => "",
    }
}

/// The pictures the dialog shows: the covers on its list, and the avatars
/// of those interested.
pub(super) fn pictures(state: &AppState) -> Vec<String> {
    let Some(dialog) = &state.events_dialog else {
        return Vec::new();
    };
    match &dialog.page {
        EventsPage::List => events_of(state, dialog)
            .iter()
            .filter_map(|event| event.cover.clone())
            .collect(),
        EventsPage::Users {
            people: Some(people),
            ..
        } => people.iter().map(|person| person.avatar.clone()).collect(),
        _ => Vec::new(),
    }
}

/// Lays out the descriptions the dialog shows, each again only when it
/// changed, and lets go of them as it closes.
pub fn abouts_sync(app: &mut crate::app::App) {
    let state = app.client.state();
    let shown: Vec<(String, String)> = match &state.events_dialog {
        None => Vec::new(),
        Some(dialog) => match &dialog.page {
            EventsPage::List => events_of(state, dialog)
                .iter()
                .filter_map(|event| Some((event.id.clone(), event.description.clone()?)))
                .collect(),
            EventsPage::Form(form) => vec![(String::new(), form.description.clone())],
            _ => Vec::new(),
        },
    };
    let server = state
        .events_dialog
        .as_ref()
        .map_or_else(String::new, |dialog| dialog.server.clone());
    let mut old = std::mem::take(&mut app.server_dialogs.abouts);
    let link = crate::theme::rgb(app.theme.mention);
    app.server_dialogs.abouts = shown
        .into_iter()
        .map(|(id, raw)| {
            if let Some(at) = old.iter().position(|(of, was, _)| *of == id && *was == raw) {
                return old.swap_remove(at);
            }
            let about = app.client.app.server_text(&server, &raw);
            let mut body = crate::markdown::parse_among(
                &about.body,
                &about.mentions,
                &about.emoji,
                link,
                "event",
                |_| true,
            );
            crate::markdown::with_emoji(&mut body, &about.emoji);
            (id, raw, body)
        })
        .collect();
}

/// The custom emoji the descriptions laid out show.
pub fn about_pictures(dialogs: &super::Dialogs) -> impl Iterator<Item = &str> {
    dialogs
        .abouts
        .iter()
        .flat_map(|(_, _, body)| &body.parts)
        .flat_map(|part| &part.runs)
        .filter_map(|run| run.emoji.as_ref().map(|(picture, _)| picture.as_str()))
}

fn events_of<'a>(state: &'a AppState, dialog: &EventsDialog) -> &'a [ServerEvent] {
    state
        .servers
        .iter()
        .find(|server| server.id == dialog.server)
        .map_or(&[], |server| server.events.as_slice())
}

/// The server's channels an event of `kind` can be in: Stage channels for a
/// stage's, the other voice channels for a voice one. Discord refuses one
/// in a channel of the other kind.
fn channels_for<'a>(state: &'a AppState, server: &str, kind: u8) -> Vec<&'a ChatRoom> {
    state
        .servers
        .iter()
        .find(|known| known.id == server)
        .into_iter()
        .flat_map(|server| &server.channels)
        .filter_map(|room| state.rooms.iter().find(|known| &known.id == room))
        .map(std::sync::Arc::as_ref)
        .filter(|room| room.voice && (room.mark.kind == MarkKind::Stage) == (kind == EVENT_STAGE))
        .collect()
}

/// The channel the event being written moves to as its kind turns to
/// `kind`: the first of that kind, when the one chosen isn't of it.
pub(super) fn channel_of_kind(state: &AppState, kind: u8) -> Option<String> {
    let dialog = state.events_dialog.as_ref()?;
    let EventsPage::Form(form) = &dialog.page else {
        return None;
    };
    if form.started || kind == EVENT_EXTERNAL {
        return None;
    }
    let chosen = form.room.as_ref()?;
    let channels = channels_for(state, &dialog.server, kind);
    if channels.iter().any(|room| room.id == *chosen) {
        return None;
    }
    channels.first().map(|room| room.id.clone())
}

fn act(action: EventsAction) -> Message {
    message(Event::Events(action))
}

impl<'a> View<'a> {
    pub(super) fn events_view(self) -> Option<Element<'a, Message>> {
        let dialog = self.cx.state.events_dialog.as_ref()?;
        let theme = self.cx.look.theme;
        let close = act(EventsAction::Close);
        if let Some(ask) = &dialog.rsvp {
            return Some(self.rsvp_picker(dialog, ask));
        }
        let name_of = |event: &str| {
            events_of(self.cx.state, dialog)
                .iter()
                .find(|known| known.id == event)
        };
        let mut body = match &dialog.page {
            EventsPage::List => self.events_list(dialog),
            EventsPage::Users { event, people } => {
                self.event_users(dialog, event, people.as_deref())
            }
            EventsPage::Form(form) if form.confirming => vec![
                self.cx
                    .look
                    .dialog_head(tr("Edit all Events in this Series"), close.clone()),
                form::note(theme, tr("Are you sure you want to edit this event?")),
                form::note(
                    theme,
                    tr("Editing this event will also update all events in this series."),
                ),
            ],
            EventsPage::Form(form) => self.event_form(dialog, form),
            EventsPage::Series(event) => self.event_series(dialog, event),
            EventsPage::Cancel { event, occurrence } => {
                let series = occurrence.is_none()
                    && name_of(event).is_some_and(|known| known.repeat != EventRepeat::Never);
                let mut body = vec![
                    self.cx.look.dialog_head(tr("Cancel Event?"), close.clone()),
                    form::note(theme, tr("Are you sure you want to cancel this event?")),
                ];
                if series {
                    body.push(form::note(
                        theme,
                        tr("Canceling this event will also cancel all events in this series."),
                    ));
                }
                body
            }
            EventsPage::End(_) => vec![
                self.cx.look.dialog_head(tr("End Event"), close.clone()),
                form::note(theme, tr("Are you sure you want to end the event?")),
            ],
            EventsPage::Delete(event) => {
                let name = name_of(event).map_or_else(String::new, |known| known.name.clone());
                vec![
                    self.cx.look.dialog_head(tr("Delete Event"), close.clone()),
                    form::note(
                        theme,
                        t(format!(
                            "Are you sure you want to delete {name}? This can't be undone."
                        )),
                    ),
                ]
            }
        };
        if let Some(error) = &dialog.error {
            body.push(form::note_in(t(error), theme.danger_text));
        }
        let back = |label: &'static str| -> Element<'a, Message> {
            action(theme, tr(label), Kind::Ghost, Some(act(EventsAction::Back))).into()
        };
        let foot: Vec<Element<'a, Message>> = match &dialog.page {
            EventsPage::List => vec![],
            EventsPage::Series(_) => vec![back("Back")],
            EventsPage::Cancel { event, occurrence } => {
                let all = occurrence.is_none()
                    && name_of(event).is_some_and(|known| known.repeat != EventRepeat::Never);
                vec![
                    back("Never Mind"),
                    action(
                        theme,
                        if all {
                            tr("Cancel all Events")
                        } else {
                            tr("Cancel Event")
                        },
                        Kind::Danger,
                        (!dialog.busy).then(|| act(EventsAction::ConfirmCancel)),
                    )
                    .into(),
                ]
            }
            EventsPage::End(_) => vec![
                back("Cancel"),
                action(
                    theme,
                    tr("Yes, end the event"),
                    Kind::Danger,
                    (!dialog.busy).then(|| act(EventsAction::ConfirmEnd)),
                )
                .into(),
            ],
            EventsPage::Form(form) if form.confirming => vec![
                back("Never Mind"),
                action(
                    theme,
                    tr("Save Event"),
                    Kind::Primary,
                    (!dialog.busy).then(|| act(EventsAction::Save)),
                )
                .into(),
            ],
            EventsPage::Form(form) if form.occurrence.is_none() && form.step + 1 < EVENT_STEPS => {
                vec![
                    back("Back"),
                    action(
                        theme,
                        tr("Next"),
                        Kind::Primary,
                        Some(act(EventsAction::Next)),
                    )
                    .into(),
                ]
            }
            EventsPage::Users { .. } => vec![back("Back")],
            EventsPage::Form(form) => vec![
                back("Back"),
                action(
                    theme,
                    if form.editing.is_some() {
                        tr("Save Event")
                    } else {
                        tr("Create Event")
                    },
                    Kind::Primary,
                    (!dialog.busy).then(|| act(EventsAction::Save)),
                )
                .into(),
            ],
            EventsPage::Delete(_) => vec![
                back("Cancel"),
                action(
                    theme,
                    tr("Delete Event"),
                    Kind::Danger,
                    (!dialog.busy).then(|| act(EventsAction::Delete)),
                )
                .into(),
            ],
        };
        if !foot.is_empty() {
            body.push(buttons(foot));
        }
        Some(self.cx.look.framed(body, WIDTH, close))
    }

    /// The events, soonest first, with Create Event for those who may.
    fn events_list(self, dialog: &'a EventsDialog) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let events = events_of(self.cx.state, dialog);
        let title = match events.len() {
            0 => tr("Events").to_owned(),
            1 => tr("1 Event").to_owned(),
            count => t(format!("{count} Events")),
        };
        let mut body = vec![self.cx.look.dialog_head(title, act(EventsAction::Close))];
        if self.cx.app.may_create_events(&dialog.server) {
            body.push(
                row![
                    container(form::note::<Message>(
                        theme,
                        tr("Plan something for the server: a game night, a stage talk, a meetup.")
                    ))
                    .width(Length::Fill),
                    action(
                        theme,
                        tr("Create Event"),
                        Kind::Primary,
                        (!dialog.busy).then(|| act(EventsAction::New))
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        if events.is_empty() {
            body.push(form::note(
                theme,
                if dialog.loading {
                    tr("Loading...")
                } else {
                    tr("No upcoming events")
                },
            ));
            return body;
        }
        let mut cards = column![].spacing(12);
        for event in events {
            cards = cards.push(self.event_card(dialog, event));
        }
        body.push(
            container(
                scroll_view(cards.padding(iced::Padding {
                    right: 10.0,
                    ..iced::Padding::ZERO
                }))
                .width(Length::Fill),
            )
            .max_height(LIST_HEIGHT)
            .into(),
        );
        body
    }

    /// An event's description, with its Markdown and custom emoji.
    fn about(self, event: &str) -> Option<Element<'a, Message>> {
        let (_, _, body) = self.s.abouts.iter().find(|(id, ..)| id == event)?;
        let look = crate::markdown::Look {
            size: 14.0,
            line_height: 18.0,
            ink: self.cx.look.theme.secondary,
        };
        Some(self.cx.body_view(body, usize::MAX, 0, look))
    }

    /// One event's card.
    fn event_card(self, dialog: &'a EventsDialog, event: &'a ServerEvent) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut card = column![].spacing(6);
        if let Some(handle) = event.cover.as_deref().and_then(|cover| {
            self.cx
                .picture(cover, COVER_WIDTH as u32, COVER_HEIGHT as u32, true)
        }) {
            card = card.push(
                iced::widget::image(handle)
                    .width(COVER_WIDTH)
                    .height(COVER_HEIGHT),
            );
        }
        let twelve = self.cx.layout.prefs.twelve_hour_clock;
        let when = if event.active {
            tr("Happening now").to_owned()
        } else {
            t(backcord_core::clock::event(
                u64::try_from(event.start).unwrap_or_default(),
                event.end.and_then(|end| u64::try_from(end).ok()),
                backcord_core::clock::now_ms() / 1000,
                twelve,
            ))
        };
        card = card.push(text(when).size(14).font(BOLD).color(if event.active {
            theme.live
        } else {
            theme.muted
        }));
        card = card.push(
            text(event.name.as_str())
                .size(18)
                .font(BOLD)
                .color(theme.text)
                .width(Length::Fill),
        );
        if let Some(about) = self.about(&event.id) {
            card = card.push(about);
        }
        let place = match (&event.location, &event.room) {
            (Some(location), _) => location.clone(),
            (None, Some(room)) => self
                .cx
                .state
                .rooms
                .iter()
                .find(|known| &known.id == room)
                .map_or_else(String::new, |known| known.name.clone()),
            (None, None) => String::new(),
        };
        let mut details = Vec::new();
        if !place.is_empty() {
            details.push(place);
        }
        if let Some(creator) = &event.creator {
            details.push(t(format!("by {creator}")));
        }
        if !details.is_empty() {
            card = card.push(form::note(theme, details.join(" · ")));
        }
        // One under way on a stage: how the stage goes, and the way there.
        let stage = event
            .room
            .as_deref()
            .filter(|_| event.active && event.kind == EVENT_STAGE);
        if let Some(live) = stage.and_then(|room| self.cx.app.live_stage(room)) {
            card = card.push(form::note_in(
                format!(
                    "{} · {} · {}",
                    tr("Live stage"),
                    t(format!("{} speaking", live.speakers)),
                    t(format!("{} in audience", live.audience)),
                ),
                theme.live,
            ));
        }
        if self.private_room(event.room.as_deref()) {
            card = card.push(form::note(
                theme,
                tr("Only members who can view this channel can see this event."),
            ));
        }
        let recurring = event.repeat != EventRepeat::Never;
        let shown = recurring
            .then(|| occurrences(event, 1).into_iter().next())
            .flatten();
        if shown.as_ref().is_some_and(|shown| shown.canceled) {
            card = card.push(form::note_in(tr("Canceled"), theme.danger_text));
        }
        let marking = dialog.marking.as_deref() == Some(event.id.as_str());
        let guild = dialog.guild();
        let link = format!("https://discord.com/events/{guild}/{}", event.id);
        let interested = event.interested_here();
        let voice = &self.cx.state.voice;
        let to_stage = stage.map(|room| {
            let there = voice.active() && voice.room.as_deref() == Some(room);
            action(
                theme,
                if there {
                    tr("Open Stage")
                } else {
                    tr("Join Stage")
                },
                Kind::Success,
                Some(act(EventsAction::GoToStage(event.id.clone()))),
            )
        });
        let mut acts = row![
            to_stage,
            action(
                theme,
                if interested {
                    tr("Interested ✓")
                } else {
                    tr("Interested")
                },
                if interested {
                    Kind::Primary
                } else {
                    Kind::Plain
                },
                (!marking).then(|| act(EventsAction::ToggleInterest(event.id.clone()))),
            ),
            action(
                theme,
                t(format!("{} interested", event.interested)),
                Kind::Ghost,
                Some(act(EventsAction::Users(event.id.clone()))),
            ),
            action(
                theme,
                tr("Share"),
                Kind::Ghost,
                Some(message(Event::CopyEventLink(link)))
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if interested {
            acts = acts.push(action(
                theme,
                tr("Mark as Not Interested"),
                Kind::Ghost,
                (!marking).then(|| act(EventsAction::NotInterested(event.id.clone()))),
            ));
        }
        let id = || event.id.clone();
        if self
            .cx
            .app
            .event_invite_channel(&dialog.server, event)
            .is_some()
        {
            acts = acts.push(action(
                theme,
                tr("Invite"),
                Kind::Ghost,
                Some(act(EventsAction::Invite(id()))),
            ));
        }
        acts = acts.push(action(
            theme,
            tr("Add to Calendar"),
            Kind::Ghost,
            Some(act(EventsAction::Calendar(id()))),
        ));
        if recurring {
            acts = acts.push(action(
                theme,
                tr("Events in series"),
                Kind::Ghost,
                Some(act(EventsAction::Series(id()))),
            ));
        }
        if self.cx.layout.developer_mode {
            acts = acts.push(action(
                theme,
                tr("Copy Event ID"),
                Kind::Ghost,
                Some(message(Event::CopyEventLink(id()))),
            ));
            if let Some(shown) = &shown {
                acts = acts.push(action(
                    theme,
                    tr("Copy Recurrence ID"),
                    Kind::Ghost,
                    Some(message(Event::CopyEventLink(shown.id.clone()))),
                ));
            }
        }
        if self.cx.app.may_manage_event(&dialog.server, event) {
            let busy = dialog.busy;
            let this = |make: fn(String, i64) -> EventsAction| {
                shown
                    .as_ref()
                    // Only offered while the event isn't going on.
                    .filter(|_| !busy)
                    .map(|shown| act(make(event.id.clone(), shown.original)))
            };
            if recurring && !event.active {
                acts = acts.push(action(
                    theme,
                    tr("Edit this Event"),
                    Kind::Ghost,
                    this(|event, original| EventsAction::EditOccurrence { event, original }),
                ));
            }
            acts = acts.push(action(
                theme,
                if recurring {
                    tr("Edit all Events in this Series")
                } else {
                    tr("Edit")
                },
                Kind::Ghost,
                (!busy).then(|| act(EventsAction::Edit(id()))),
            ));
            if event.active {
                acts = acts.push(action(
                    theme,
                    tr("End Event"),
                    Kind::Danger,
                    (!busy).then(|| act(EventsAction::End(id()))),
                ));
            } else {
                acts = acts.push(action(
                    theme,
                    tr("Start Event"),
                    Kind::Plain,
                    (!busy).then(|| act(EventsAction::Start(id()))),
                ));
                match &shown {
                    Some(shown) if shown.changed => {
                        acts = acts.push(action(
                            theme,
                            tr("Restore Event"),
                            Kind::Plain,
                            this(|event, original| EventsAction::Restore { event, original }),
                        ));
                    }
                    Some(_) => {
                        acts = acts.push(action(
                            theme,
                            tr("Cancel this Event"),
                            Kind::Danger,
                            this(|event, original| EventsAction::CancelOccurrence {
                                event,
                                original,
                            }),
                        ));
                    }
                    None => {}
                }
                acts = acts.push(action(
                    theme,
                    if recurring {
                        tr("Cancel all Events in this Series")
                    } else {
                        tr("Cancel Event")
                    },
                    Kind::Danger,
                    (!busy).then(|| act(EventsAction::Cancel(id()))),
                ));
            }
            acts = acts.push(action(
                theme,
                tr("Delete"),
                Kind::Danger,
                (!busy).then(|| act(EventsAction::AskDelete(id()))),
            ));
        }
        card = card.push(acts.wrap());
        if dialog.calendar.as_deref() == Some(event.id.as_str()) {
            card = card.push(
                row![
                    action(
                        theme,
                        tr("Add to Google Calendar"),
                        Kind::Plain,
                        Some(act(EventsAction::AddToCalendar(id(), CalendarSite::Google))),
                    ),
                    action(
                        theme,
                        tr("Add to Yahoo"),
                        Kind::Plain,
                        Some(act(EventsAction::AddToCalendar(id(), CalendarSite::Yahoo))),
                    ),
                    action(
                        theme,
                        tr("Download ICS file"),
                        Kind::Plain,
                        Some(message(Event::SaveIcs(id()))),
                    ),
                ]
                .spacing(6)
                .wrap(),
            );
        }
        let sunken = theme.sunken;
        container(card)
            .padding(14)
            .width(Length::Fill)
            .style(move |_| rounded(sunken, 8))
            .into()
    }

    /// "Do you want to also end the event?", as Discord asks a host who
    /// leaves the channel of their event under way.
    pub(super) fn end_event_view(self) -> Option<Element<'a, Message>> {
        self.cx.state.end_event.as_ref()?;
        let theme = self.cx.look.theme;
        let close = act(EventsAction::EndOnLeave(None));
        let body = vec![
            self.cx
                .look
                .dialog_head(tr("Do you want to also end the event?"), close.clone()),
            form::note(
                theme,
                tr(
                    "If no one is in the channel, the event will automatically end once it feels lonely.",
                ),
            ),
            buttons(vec![
                action(
                    theme,
                    tr("No, just disconnect"),
                    Kind::Ghost,
                    Some(act(EventsAction::EndOnLeave(Some(false)))),
                )
                .into(),
                action(
                    theme,
                    tr("Yes, end the event"),
                    Kind::Danger,
                    Some(act(EventsAction::EndOnLeave(Some(true)))),
                )
                .into(),
            ]),
        ];
        Some(self.cx.look.framed(body, RSVP_WIDTH, close))
    }

    /// Discord's RSVP picker for a recurring event: "I am interested
    /// in..." or "I am not interested in...", then only this event or all
    /// events in the series.
    fn rsvp_picker(self, dialog: &'a EventsDialog, ask: &RsvpAsk) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let close = act(EventsAction::Rsvp(None));
        let name = events_of(self.cx.state, dialog)
            .iter()
            .find(|known| known.id == ask.event)
            .map_or("", |known| known.name.as_str());
        let choice = |label: &'static str, series: bool| -> Element<'a, Message> {
            action(
                theme,
                tr(label),
                Kind::Plain,
                Some(act(EventsAction::Rsvp(Some(series)))),
            )
            .wide(40.0)
            .into()
        };
        let body = vec![
            self.cx.look.dialog_head(
                if ask.interested {
                    tr("I am interested in...")
                } else {
                    tr("I am not interested in...")
                },
                close.clone(),
            ),
            form::note(theme, name.to_owned()),
            column![
                choice("Only this event", false),
                choice("All events in this series", true),
            ]
            .spacing(8)
            .into(),
            buttons(vec![
                action(theme, tr("Cancel"), Kind::Ghost, Some(close.clone())).into(),
            ]),
        ];
        self.cx.look.framed(body, RSVP_WIDTH, close)
    }

    /// Who's interested in an event.
    fn event_users(
        self,
        dialog: &'a EventsDialog,
        event: &str,
        people: Option<&'a [backcord_core::chat::EventPerson]>,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let name = events_of(self.cx.state, dialog)
            .iter()
            .find(|known| known.id == event)
            .map_or("", |known| known.name.as_str());
        let mut body = vec![
            self.cx
                .look
                .dialog_head(t(format!("Interested in {name}")), act(EventsAction::Close)),
        ];
        let Some(people) = people else {
            // Once it failed, only why shows.
            if dialog.error.is_none() {
                body.push(form::coming(theme, tr("Loading...")));
            }
            return body;
        };
        if people.is_empty() {
            body.push(form::note(theme, tr("No one is interested yet.")));
            return body;
        }
        let mut list = column![].spacing(4);
        for person in people {
            list = list.push(
                row![
                    self.cx.avatar(
                        Some(person.avatar.as_str()),
                        &person.name,
                        AVATAR,
                        AVATAR / 2.0,
                        1.0
                    ),
                    crate::elide::elide(person.name.as_str())
                        .size(16)
                        .color(theme.text),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        body.push(
            container(scroll_view(list.padding(iced::Padding::ZERO.right(12))).width(Length::Fill))
                .max_height(LIST_HEIGHT)
                .into(),
        );
        body
    }

    /// Whether an event's channel is private: Discord's lock, @everyone
    /// can't see it.
    fn private_room(self, room: Option<&str>) -> bool {
        room.is_some_and(|room| {
            self.cx
                .state
                .rooms
                .iter()
                .any(|known| known.id == room && known.mark.private)
        })
    }

    /// "Events in series": the next occurrences of a recurring event, each
    /// with Edit this Event, Cancel this Event or Restore Event for those
    /// who may, and its Copy Recurrence ID in developer mode.
    fn event_series(self, dialog: &'a EventsDialog, id: &str) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let Some(event) = events_of(self.cx.state, dialog)
            .iter()
            .find(|known| known.id == id)
        else {
            return vec![
                self.cx
                    .look
                    .dialog_head(tr("Events in series"), act(EventsAction::Close)),
            ];
        };
        let mut body = vec![
            self.cx
                .look
                .dialog_head(event.name.as_str(), act(EventsAction::Close)),
            form::heading(theme, tr("EVENTS IN SERIES")),
        ];
        let twelve = self.cx.layout.prefs.twelve_hour_clock;
        let manage = self.cx.app.may_manage_event(&dialog.server, event);
        let busy = dialog.busy;
        let mut list = column![].spacing(16);
        for (index, occurrence) in occurrences(event, SERIES_SHOWN).into_iter().enumerate() {
            let when = if index == 0 && event.active {
                tr("Happening now").to_owned()
            } else {
                t(backcord_core::clock::event(
                    u64::try_from(occurrence.start).unwrap_or_default(),
                    occurrence.end.and_then(|end| u64::try_from(end).ok()),
                    backcord_core::clock::now_ms() / 1000,
                    twelve,
                ))
            };
            let mut line = row![
                text(when)
                    .size(14)
                    .color(if occurrence.canceled {
                        theme.muted
                    } else {
                        theme.text
                    })
                    .width(Length::Fill)
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            if occurrence.canceled {
                line = line.push(text(tr("Canceled")).size(12).color(theme.danger_text));
            }
            // Under the date, and on as many lines as they take: beside it,
            // longer words than English's left it no room.
            let mut choices: Vec<Element<'a, Message>> = vec![];
            let (event_id, original) = (event.id.clone(), occurrence.original);
            let under_way = index == 0 && event.active;
            if manage && !under_way {
                let make = |change: EventsAction| (!busy).then(|| act(change));
                if !occurrence.canceled {
                    choices.push(
                        action(
                            theme,
                            tr("Edit this Event"),
                            Kind::Ghost,
                            make(EventsAction::EditOccurrence {
                                event: event_id.clone(),
                                original,
                            }),
                        )
                        .into(),
                    );
                }
                let last = if occurrence.changed {
                    action(
                        theme,
                        tr("Restore Event"),
                        Kind::Plain,
                        make(EventsAction::Restore {
                            event: event_id.clone(),
                            original,
                        }),
                    )
                } else {
                    action(
                        theme,
                        tr("Cancel this Event"),
                        Kind::Danger,
                        make(EventsAction::CancelOccurrence {
                            event: event_id.clone(),
                            original,
                        }),
                    )
                };
                choices.push(last.into());
            }
            if self.cx.layout.developer_mode {
                choices.push(
                    action(
                        theme,
                        tr("Copy Recurrence ID"),
                        Kind::Ghost,
                        Some(message(Event::CopyEventLink(occurrence.id))),
                    )
                    .into(),
                );
            }
            let choices = (!choices.is_empty()).then(|| form::buttons(choices));
            list = list.push(column![line].push(choices).spacing(4));
        }
        body.push(
            container(scroll_view(list.padding(iced::Padding::ZERO.right(12))).width(Length::Fill))
                .max_height(LIST_HEIGHT)
                .into(),
        );
        body
    }

    /// Making or changing an event in Discord's three steps, Location,
    /// Event Info and Review, or changing one occurrence's times.
    fn event_form(
        self,
        dialog: &'a EventsDialog,
        form_: &'a EventForm,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        if form_.occurrence.is_some() {
            let mut body = vec![
                self.cx
                    .look
                    .dialog_head(tr("Edit this Event"), act(EventsAction::Close)),
            ];
            body.extend(self.event_times(form_, false));
            return body;
        }
        let title = if form_.editing.is_some() {
            tr("Edit Event")
        } else {
            tr("Create Event")
        };
        let mut steps = row![].spacing(16);
        for (index, label) in ["Location", "Event Info", "Review"].into_iter().enumerate() {
            let here = usize::from(form_.step) == index;
            steps = steps.push(
                text(tr(label))
                    .size(14)
                    .font(if here { BOLD } else { iced::Font::default() })
                    .color(if here { theme.text } else { theme.muted }),
            );
        }
        let mut body = vec![
            self.cx.look.dialog_head(title, act(EventsAction::Close)),
            steps.into(),
        ];
        match form_.step {
            0 => body.extend(self.event_place(dialog, form_)),
            1 => body.extend(self.event_info(form_)),
            _ => body.extend(self.event_review(form_)),
        }
        body
    }

    /// The Location step: where the event is, its channel or location.
    fn event_place(
        self,
        dialog: &'a EventsDialog,
        form_: &'a EventForm,
    ) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let kinds = [
            tr("Stage Channel"),
            tr("Voice Channel"),
            tr("Somewhere Else"),
        ];
        let chosen = match form_.kind {
            EVENT_STAGE => 0,
            EVENT_EXTERNAL => 2,
            _ => 1,
        };
        let mut body = vec![
            form::heading(theme, tr("WHERE IS YOUR EVENT?")),
            form::note(theme, tr("So no one gets lost on where to go.")),
        ];
        if form_.started {
            body.extend([
                form::note(theme, kinds[chosen].to_owned()),
                form::note(
                    theme,
                    tr("You cannot edit the location type of an event after it starts."),
                ),
            ]);
        } else {
            body.push(controls::choices_within(
                theme,
                &kinds,
                chosen,
                WIDTH - 40.0,
                |index| {
                    act(EventsAction::Field(EventField::Kind(
                        [EVENT_STAGE, EVENT_VOICE, EVENT_EXTERNAL][index],
                    )))
                },
            ));
        }
        body.push(form::note(
            theme,
            match form_.kind {
                EVENT_STAGE => tr("Great for larger community audio events."),
                EVENT_EXTERNAL => tr("Text channel, external link or in-person location"),
                _ => tr("Hang out with voice, video, Screen Share and Go Live"),
            },
        ));
        let field = |change: fn(String) -> EventField| {
            move |typed: String| act(EventsAction::Field(change(typed)))
        };
        if form_.kind == EVENT_EXTERNAL {
            body.extend([
                form::heading(theme, tr("LOCATION")),
                form::field(
                    theme,
                    "event-location",
                    tr("Add a location, link, or something."),
                    &form_.location,
                )
                .padding([8.0, 10.0])
                .on_input(field(EventField::Location))
                .into(),
            ]);
            return body;
        }
        body.push(form::heading(theme, tr("CHANNEL")));
        let channels = channels_for(self.cx.state, &dialog.server, form_.kind);
        if channels.is_empty() {
            body.push(form::note(
                theme,
                if form_.kind == EVENT_STAGE {
                    tr("This server has no Stage channels.")
                } else {
                    tr("This server has no voice channels.")
                },
            ));
        }
        let mut picks = row![].spacing(6);
        for room in channels {
            let picked = form_.room.as_ref() == Some(&room.id);
            picks = picks.push(action(
                theme,
                room.name.as_str(),
                if picked { Kind::Primary } else { Kind::Plain },
                Some(act(EventsAction::Field(EventField::Room(room.id.clone())))),
            ));
        }
        body.push(picks.wrap().into());
        if self.private_room(form_.room.as_deref()) {
            body.push(form::note(
                theme,
                tr("Events in private channels will only be visible to people who can access that channel."),
            ));
        }
        body
    }

    /// The Event Info step: its topic, when, how often, what it says and
    /// its cover.
    fn event_info(self, form_: &'a EventForm) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let field = |change: fn(String) -> EventField| {
            move |typed: String| act(EventsAction::Field(change(typed)))
        };
        let mut body = vec![
            form::heading(theme, tr("EVENT TOPIC")),
            form::field(theme, NAME_FIELD, tr("What's your event?"), &form_.name)
                .padding([8.0, 10.0])
                .on_input(field(EventField::Name))
                .into(),
        ];
        body.extend(self.event_times(form_, true));
        body.extend([
            form::heading(theme, tr("DESCRIPTION")),
            self.about_field(),
            form::heading(theme, tr("COVER IMAGE")),
        ]);
        let cover = match &form_.cover {
            Some(path) => std::path::Path::new(path)
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            None if form_.has_cover => tr("The event keeps its cover.").to_owned(),
            None => tr("No cover image").to_owned(),
        };
        body.push(
            row![
                container(form::note::<Message>(theme, cover)).width(Length::Fill),
                action(
                    theme,
                    tr("Upload Image"),
                    Kind::Plain,
                    Some(message(Event::PickCover))
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
        body
    }

    /// The description's field, several lines high: Enter breaks the line,
    /// and past five it scrolls.
    fn about_field(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (sunken, edge) = (theme.sunken, theme.line);
        let field = Field::new(
            &self.s.event_about,
            iced::widget::Id::new("event-description"),
            tr("Tell people a little more about your event.").to_owned(),
            |event| message(Event::About(event)),
            Colors {
                ground: sunken,
                text: theme.text,
                placeholder: theme.muted,
                selection: theme.selection,
            },
        )
        .size(14.0)
        .line_height(ABOUT_LINE)
        .lines(ABOUT_LINES)
        .breaks()
        .passes(crate::app::focus::passes_tab)
        .padding(iced::Padding::from([ABOUT_PAD, 10.0]))
        .radius(4.0);
        container(field)
            .width(Length::Fill)
            .height(ABOUT_LINE * ABOUT_LINES + 2.0 * ABOUT_PAD + 2.0)
            .padding(1)
            .clip(true)
            .style(move |_| container::Style {
                border: crate::style::edge(edge, 4.0),
                ..rounded(sunken, 4.0)
            })
            .into()
    }

    /// When it starts, how often (`frequency`, for a whole event) and when
    /// it ends.
    fn event_times(self, form_: &'a EventForm, frequency: bool) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let field = |change: fn(String) -> EventField| {
            move |typed: String| act(EventsAction::Field(change(typed)))
        };
        let mut body = vec![
            form::heading(theme, tr("START DATE AND TIME")),
            row![
                form::field(theme, "event-start-date", "YYYY-MM-DD", &form_.start_date)
                    .padding([8.0, 10.0])
                    .on_input(field(EventField::StartDate)),
                form::field(theme, "event-start-time", "HH:MM", &form_.start_time)
                    .padding([8.0, 10.0])
                    .on_input(field(EventField::StartTime)),
            ]
            .spacing(8)
            .into(),
        ];
        if frequency {
            body.extend([
                form::heading(theme, tr("EVENT FREQUENCY")),
                form::dropdown(
                    EventRepeat::ALL
                        .iter()
                        .map(|&repeat| t(form_.repeat_words(repeat)))
                        .collect(),
                    EventRepeat::ALL
                        .iter()
                        .position(|&repeat| repeat == form_.repeat),
                    self.s.frequency,
                    message(Event::Frequency),
                    |index| {
                        act(EventsAction::Field(EventField::Repeat(
                            EventRepeat::ALL[index],
                        )))
                    },
                )
                .view(self.cx.look),
            ]);
        }
        body.extend([
            form::heading(
                theme,
                if form_.kind == EVENT_EXTERNAL {
                    tr("END DATE AND TIME")
                } else {
                    tr("END DATE AND TIME (OPTIONAL)")
                },
            ),
            row![
                form::field(theme, "event-end-date", "YYYY-MM-DD", &form_.end_date)
                    .padding([8.0, 10.0])
                    .on_input(field(EventField::EndDate)),
                form::field(theme, "event-end-time", "HH:MM", &form_.end_time)
                    .padding([8.0, 10.0])
                    .on_input(field(EventField::EndTime)),
            ]
            .spacing(8)
            .into(),
        ]);
        body
    }

    /// The Review step: the event's card as it will show, what happens
    /// when its time comes, and for a voice channel Discord's tip to try a
    /// stage.
    fn event_review(self, form_: &'a EventForm) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let Ok(draft) = form_.draft(i64::MIN) else {
            return vec![];
        };
        let twelve = self.cx.layout.prefs.twelve_hour_clock;
        let channel = form_
            .room
            .as_ref()
            .and_then(|room| self.cx.state.rooms.iter().find(|known| &known.id == room))
            .map_or_else(String::new, |room| room.name.clone());
        let mut card = column![
            text(t(backcord_core::clock::event(
                u64::try_from(draft.start).unwrap_or_default(),
                draft.end.and_then(|end| u64::try_from(end).ok()),
                backcord_core::clock::now_ms() / 1000,
                twelve,
            )))
            .size(14)
            .font(BOLD)
            .color(theme.muted),
            text(draft.name.clone())
                .size(18)
                .font(BOLD)
                .color(theme.text)
                .width(Length::Fill),
        ]
        .spacing(6);
        if !draft.description.is_empty()
            && let Some(about) = self.about("")
        {
            card = card.push(about);
        }
        card = card.push(form::note(
            theme,
            draft.location.unwrap_or_else(|| channel.clone()),
        ));
        let sunken = theme.sunken;
        let mut body = vec![
            container(card)
                .padding(14)
                .width(Length::Fill)
                .style(move |_| rounded(sunken, 8))
                .into(),
            form::note(
                theme,
                if form_.kind == EVENT_EXTERNAL {
                    tr("This event will auto start when it's time.").to_owned()
                } else {
                    t(format!(
                        "When it's time, visit {channel} to start the event!"
                    ))
                },
            ),
        ];
        if form_.kind == EVENT_VOICE {
            body.extend([
                text(tr("Try using a Stage channel!"))
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .into(),
                form::note(theme, tr("Good for: Q&A, AMA, Panel Discussion")),
            ]);
        }
        body
    }
}
