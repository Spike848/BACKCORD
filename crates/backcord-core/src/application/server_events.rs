//! A Discord server's Events dialog, which its "N Events" row opens, as
//! Discord's client has it: the events that haven't ended, each with its
//! Interested button, who's interested and its link; and, for those who may,
//! making an event, changing it, starting or ending it, cancelling it and
//! deleting it. The events themselves are the server's
//! ([`ServerEvent`]s, from the snapshot), so the gateway's changes show at
//! once; the dialog keeps only its page, the form and what's on its way.

use super::*;
use crate::chat::{
    EventDraft, EventPerson, EventPreview, EventRepeat, EventsAnswer, EventsCommand,
    OccurrenceChange, Permission, RsvpStep, ServerEvent,
};

use super::{
    event_calendar::{CalendarSite, calendar_link, occurrences},
    polls::UNSENT,
};

/// How many events' forms are kept that Discord hasn't taken: past it, the
/// oldest goes.
const MOST_SENT: usize = 8;
/// How many occurrences of a recurring event "Events in series" lists.
pub const SERIES_SHOWN: usize = 5;
/// The form's steps for a whole event, as Discord's: Location, Event Info
/// and Review.
pub const EVENT_STEPS: u8 = 3;

/// The longest an event's name, location and description may be, as
/// Discord takes them.
pub const EVENT_NAME_LIMIT: usize = 100;
pub const EVENT_LOCATION_LIMIT: usize = 100;
pub const EVENT_DESCRIPTION_LIMIT: usize = 1000;
/// Where an event happens, as `entity_type` says.
pub const EVENT_STAGE: u8 = 1;
pub const EVENT_VOICE: u8 = 2;
pub const EVENT_EXTERNAL: u8 = 3;

/// The Events dialog, while it's open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventsDialog {
    /// The server, by its id.
    pub server: String,
    pub page: EventsPage,
    /// The list is being asked of Discord, for the counts.
    pub loading: bool,
    /// A change is on its way, and its number.
    pub busy: bool,
    pub ask: u64,
    /// The event whose Interested button was pressed, until Discord answers.
    pub marking: Option<String>,
    /// The RSVP picker a recurring event's Interested or Mark as Not
    /// Interested opened.
    pub rsvp: Option<RsvpAsk>,
    pub error: Option<String>,
    /// The event whose Add to Calendar choices show.
    pub calendar: Option<String>,
}

/// An event's form on its way to Discord, kept through its dialog closing
/// or showing another page: refused, it comes back with what was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventSent {
    /// The server, by its id.
    pub server: String,
    /// The number its answer comes with.
    pub ask: u64,
    pub form: Box<EventForm>,
    /// Why Discord refused it, once it did and the form wasn't showing: the
    /// server's Events dialog opens on it.
    pub refused: Option<String>,
}

/// What Discord's RSVP picker asks of a recurring event: "I am interested
/// in..." or "I am not interested in...", only this event or all events in
/// the series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RsvpAsk {
    pub event: String,
    pub interested: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsPage {
    List,
    /// Who's interested in an event, once Discord answered.
    Users {
        event: String,
        people: Option<Vec<EventPerson>>,
    },
    Form(Box<EventForm>),
    /// Asking before deleting an event.
    Delete(String),
    /// "Events in series": the next occurrences of a recurring event.
    Series(String),
    /// "Cancel Event?": the event, or the one occurrence of it that would
    /// start at `occurrence` (Unix seconds).
    Cancel {
        event: String,
        occurrence: Option<i64>,
    },
    /// "Are you sure you want to end the event?", for one somewhere else.
    End(String),
}

/// The event form, as Discord's has it, with its times as written: a date
/// `YYYY-MM-DD` and a time `HH:MM`, on this computer's clock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventForm {
    /// The event changed, none for a new one.
    pub editing: Option<String>,
    pub kind: u8,
    /// The voice or stage channel, by its room id.
    pub room: Option<String>,
    pub location: String,
    pub name: String,
    pub description: String,
    pub start_date: String,
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
    /// A picture file chosen as its cover; whether it has one already.
    pub cover: Option<String>,
    pub has_cover: bool,
    /// How it repeats, by its start's day.
    pub repeat: EventRepeat,
    /// Which of [`EVENT_STEPS`] shows, from 0.
    pub step: u8,
    /// "Edit this Event": the one occurrence that would start then (Unix
    /// seconds), of which only the times change.
    pub occurrence: Option<i64>,
    /// "Edit all Events in this Series": a recurring event's whole series,
    /// which Save asks about first (`confirming`).
    pub series: bool,
    pub confirming: bool,
    /// The event has started, so where it is can't change kind.
    pub started: bool,
    /// How the event changed repeats and when it starts (Unix seconds),
    /// before any change here.
    was: Option<(EventRepeat, i64)>,
    /// A field was changed since the form opened.
    written: bool,
}

/// What's done in the Events dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsAction {
    /// Open it for a server, by its id.
    Open(String),
    Close,
    /// Back to the list, from the form, the people or a question.
    Back,
    /// The Interested button: for a recurring event, the RSVP picker.
    ToggleInterest(String),
    /// Mark as Not Interested: for a recurring event, the RSVP picker.
    NotInterested(String),
    /// The RSVP picker's choice: all events in the series (true) or only
    /// this one; or closing it (none).
    Rsvp(Option<bool>),
    Users(String),
    New,
    Edit(String),
    Field(EventField),
    /// The form's next step.
    Next,
    Save,
    /// Add to Calendar's choices for an event, shown or put away; adding
    /// it to Google Calendar or Yahoo's.
    Calendar(String),
    AddToCalendar(String, CalendarSite),
    /// "Invite friends to event".
    Invite(String),
    /// "Events in series" for a recurring event.
    Series(String),
    /// One occurrence of a recurring event, by the start the series gives
    /// it: Edit this Event, Cancel this Event (which asks), or Restore Event
    /// for one changed or canceled.
    EditOccurrence {
        event: String,
        original: i64,
    },
    CancelOccurrence {
        event: String,
        original: i64,
    },
    Restore {
        event: String,
        original: i64,
    },
    /// The answers to "Cancel Event?" and "Are you sure you want to end the
    /// event?".
    ConfirmCancel,
    ConfirmEnd,
    /// Start a scheduled event now, end an active one (asking first for
    /// one somewhere else), cancel one (which asks).
    Start(String),
    End(String),
    Cancel(String),
    AskDelete(String),
    Delete,
    /// The host's prompt in the channel list, "Upcoming Event" or "Start
    /// Event": start it, by its server and id, or put it away.
    StartFromPrompt {
        server: String,
        event: String,
    },
    DismissPrompt(String),
    /// An event under way on a stage: its stage shows, joined.
    GoToStage(String),
    /// "Do you want to also end the event?" when its host leaves its
    /// channel: "Yes, end the event" (true), "No, just disconnect"
    /// (false), or staying (none).
    EndOnLeave(Option<bool>),
}

/// How long before its start the host of an event in a channel is told
/// it's coming, as Discord's "Upcoming Event".
pub const EVENT_UPCOMING: i64 = 15 * 60;

/// What Discord asks a host who leaves the channel of their event while
/// it's under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndEventAsk {
    /// The server, by its id, and the event.
    pub server: String,
    pub event: String,
}

/// A change to one of the form's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventField {
    Kind(u8),
    Room(String),
    Location(String),
    Name(String),
    Description(String),
    StartDate(String),
    StartTime(String),
    EndDate(String),
    EndTime(String),
    Cover(Option<String>),
    Repeat(EventRepeat),
}

impl EventsDialog {
    /// The server's Discord id.
    pub fn guild(&self) -> &str {
        self.server.strip_prefix("discord:").unwrap_or(&self.server)
    }

    /// Holds back what would drop a form with something written in it, the
    /// first time since it was, saying so. One on its way to Discord isn't
    /// held: [`EventSent`] keeps it.
    fn held(&mut self) -> bool {
        let written = matches!(&self.page, EventsPage::Form(form) if form.written);
        if self.busy || !written || self.error.as_deref() == Some(UNSENT) {
            return false;
        }
        self.error = Some(UNSENT.to_owned());
        true
    }

    /// Shows an event's form again, with why Discord refused it.
    fn bring_back(&mut self, mut form: Box<EventForm>, error: String) {
        form.confirming = false;
        self.page = EventsPage::Form(form);
        self.error = Some(error);
    }

    /// No answer can come any more: what was asked fails with why, and an
    /// event being written stays, to be saved again.
    pub(super) fn stopped(&mut self) {
        let mut failed = std::mem::take(&mut self.loading);
        failed |= std::mem::take(&mut self.busy);
        failed |= self.marking.take().is_some();
        failed |= matches!(&self.page, EventsPage::Users { people: None, .. });
        if failed {
            self.error = Some(STOPPED.to_owned());
        }
    }
}

impl Application {
    /// A server's events that haven't ended, soonest first.
    pub fn server_events(&self, server: &str) -> &[ServerEvent] {
        self.state
            .servers
            .iter()
            .find(|known| known.id == server)
            .map_or(&[], |known| known.events.as_slice())
    }

    /// Whether this account may make events in a server.
    pub fn may_create_events(&self, server: &str) -> bool {
        self.may(server, Permission::CreateEvents)
    }

    /// Whether this account may change, start, end, cancel and delete an
    /// event: anyone's with Manage Events, its own with Create Events.
    pub fn may_manage_event(&self, server: &str, event: &ServerEvent) -> bool {
        self.may(server, Permission::ManageEvents)
            || (self.may(server, Permission::CreateEvents)
                && event.creator_id.is_some()
                && event.creator_id == self.state.discord_user)
    }

    pub(super) fn events_action(&mut self, action: EventsAction) -> Vec<Effect> {
        let action = match action {
            EventsAction::Open(server) => return self.open_events(server),
            EventsAction::Close => {
                let dialog = &mut self.state.events_dialog;
                if !dialog.as_mut().is_some_and(EventsDialog::held) {
                    *dialog = None;
                }
                return vec![];
            }
            EventsAction::StartFromPrompt { server, event } => {
                return self.start_from_prompt(&server, event);
            }
            EventsAction::GoToStage(event) => return self.go_to_event_stage(&event),
            // Put away for this start: a recurring event's next one asks
            // again.
            EventsAction::DismissPrompt(event) => {
                let start = self
                    .state
                    .servers
                    .iter()
                    .flat_map(|server| server.events.iter())
                    .find(|known| known.id == event)
                    .map(|known| known.start);
                let dismissed = start.map(|start| (event, start));
                if let Some(dismissed) = dismissed
                    && !self.state.event_prompts_dismissed.contains(&dismissed)
                {
                    self.state.event_prompts_dismissed.push(dismissed);
                }
                return vec![];
            }
            EventsAction::EndOnLeave(choice) => return self.end_on_leave(choice),
            action => action,
        };
        let Some(dialog) = self.state.events_dialog.as_ref() else {
            return vec![];
        };
        let (server, guild) = (dialog.server.clone(), dialog.guild().to_owned());
        let found = |app: &Self, id: &str| {
            app.server_events(&server)
                .iter()
                .find(|event| event.id == id)
                .cloned()
        };
        let not_interested = matches!(action, EventsAction::NotInterested(_));
        let confirm_cancel = matches!(action, EventsAction::ConfirmCancel);
        let command = match action {
            EventsAction::Open(_)
            | EventsAction::Close
            | EventsAction::StartFromPrompt { .. }
            | EventsAction::DismissPrompt(_)
            | EventsAction::EndOnLeave(_)
            | EventsAction::GoToStage(_) => return vec![],
            EventsAction::Back => {
                self.edit_events(|dialog| {
                    // From the form's first step it goes with what was
                    // written; from the others, a step back.
                    let leaves = matches!(&dialog.page, EventsPage::Form(form)
                        if !form.confirming && (form.step == 0 || form.occurrence.is_some()));
                    if leaves && dialog.held() {
                        return;
                    }
                    dialog.error = None;
                    dialog.page = match std::mem::replace(&mut dialog.page, EventsPage::List) {
                        EventsPage::Form(mut form) if form.confirming => {
                            form.confirming = false;
                            EventsPage::Form(form)
                        }
                        EventsPage::Form(form) if form.occurrence.is_some() => {
                            EventsPage::Series(form.editing.clone().unwrap_or_default())
                        }
                        EventsPage::Form(mut form) if form.step > 0 => {
                            form.step -= 1;
                            EventsPage::Form(form)
                        }
                        EventsPage::Cancel {
                            event,
                            occurrence: Some(_),
                        } => EventsPage::Series(event),
                        _ => EventsPage::List,
                    };
                });
                self.show_refused();
                return vec![];
            }
            EventsAction::Next => {
                let now = chrono::Utc::now().timestamp();
                self.edit_events(|dialog| {
                    let EventsPage::Form(form) = &mut dialog.page else {
                        return;
                    };
                    let error = match form.step {
                        0 => form.place_error(),
                        _ => form.draft(now).err(),
                    };
                    dialog.error = error.map(str::to_owned);
                    if error.is_none() {
                        form.step = (form.step + 1).min(EVENT_STEPS - 1);
                    }
                });
                return vec![];
            }
            EventsAction::Calendar(id) => {
                self.edit_events(|dialog| {
                    dialog.calendar = (dialog.calendar.as_ref() != Some(&id)).then_some(id);
                });
                return vec![];
            }
            EventsAction::AddToCalendar(id, site) => {
                self.edit_events(|dialog| dialog.calendar = None);
                return self
                    .event_calendar(&server, &id)
                    .map(|event| Effect::OpenPage(calendar_link(site, &event)))
                    .into_iter()
                    .collect();
            }
            EventsAction::Invite(id) => {
                self.state.events_dialog = None;
                return self.open_event_invite(&server, &id);
            }
            EventsAction::Series(id) => {
                self.edit_events(|dialog| {
                    dialog.page = EventsPage::Series(id);
                    dialog.error = None;
                    dialog.calendar = None;
                });
                return vec![];
            }
            EventsAction::EditOccurrence { event, original }
            | EventsAction::CancelOccurrence { event, original }
            | EventsAction::Restore { event, original }
                if dialog.busy
                    || found(self, &event)
                        .is_none_or(|known| !self.may_manage_event(&server, &known)) =>
            {
                let _ = original;
                return vec![];
            }
            EventsAction::EditOccurrence { event, original } => {
                let Some(known) = found(self, &event) else {
                    return vec![];
                };
                let Some(occurrence) = occurrences(&known, SERIES_SHOWN)
                    .into_iter()
                    .find(|occurrence| occurrence.original == original)
                else {
                    return vec![];
                };
                let mut form = form_of(&known);
                (form.start_date, form.start_time) = local_date_time(occurrence.start);
                (form.end_date, form.end_time) =
                    occurrence.end.map(local_date_time).unwrap_or_default();
                form.occurrence = Some(original);
                form.series = false;
                self.edit_events(|dialog| {
                    dialog.page = EventsPage::Form(Box::new(form));
                    dialog.error = None;
                });
                return vec![];
            }
            EventsAction::CancelOccurrence { event, original } => {
                self.edit_events(|dialog| {
                    dialog.page = EventsPage::Cancel {
                        event,
                        occurrence: Some(original),
                    };
                    dialog.error = None;
                });
                return vec![];
            }
            EventsAction::Restore { event, original } => {
                if dialog.busy {
                    return vec![];
                }
                let exception = found(self, &event).and_then(|known| {
                    let id = crate::chat::occurrence_id(original);
                    known.exceptions.into_iter().find(|known| known.id == id)
                });
                let Some(exception) = exception else {
                    return vec![];
                };
                // Moved as well as canceled, it keeps its times.
                let change = (exception.start.is_some() || exception.end.is_some()).then_some(
                    OccurrenceChange {
                        canceled: false,
                        start: exception.start,
                        end: exception.end,
                    },
                );
                let ask = self.dialog_sends();
                EventsCommand::Occurrence {
                    guild,
                    event,
                    original,
                    change,
                    ask,
                }
            }
            EventsAction::ConfirmCancel | EventsAction::ConfirmEnd => {
                // As `dialog_sends` counts it, once it's sure to go.
                let ask = self.event_asks + 1;
                let command = match (confirm_cancel, &dialog.page) {
                    (
                        true,
                        EventsPage::Cancel {
                            event,
                            occurrence: Some(original),
                        },
                    ) => EventsCommand::Occurrence {
                        guild,
                        event: event.clone(),
                        original: *original,
                        change: Some(OccurrenceChange {
                            canceled: true,
                            ..OccurrenceChange::default()
                        }),
                        ask,
                    },
                    (
                        true,
                        EventsPage::Cancel {
                            event,
                            occurrence: None,
                        },
                    ) => EventsCommand::Status {
                        guild,
                        event: event.clone(),
                        status: 4,
                        ask,
                    },
                    (false, EventsPage::End(event)) => EventsCommand::Status {
                        guild,
                        event: event.clone(),
                        status: 3,
                        ask,
                    },
                    _ => return vec![],
                };
                if dialog.busy {
                    return vec![];
                }
                self.dialog_sends();
                command
            }
            EventsAction::ToggleInterest(id) | EventsAction::NotInterested(id) => {
                let Some(event) = found(self, &id) else {
                    return vec![];
                };
                if dialog.marking.is_some() {
                    return vec![];
                }
                let interested = !not_interested && !event.interested_here();
                if event.repeat != EventRepeat::Never {
                    self.edit_events(|dialog| {
                        dialog.rsvp = Some(RsvpAsk {
                            event: id.clone(),
                            interested,
                        });
                        dialog.error = None;
                    });
                    return vec![];
                }
                if self.state.preview || event.mine == interested {
                    return vec![];
                }
                self.edit_events(|dialog| dialog.marking = Some(id.clone()));
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SetEventInterest {
                        interested,
                        preview: Box::new(preview_of(&guild, &event)),
                    },
                ))];
            }
            EventsAction::Rsvp(choice) => {
                let ask = self
                    .state
                    .events_dialog
                    .as_mut()
                    .and_then(|dialog| dialog.rsvp.take());
                let (Some(series), Some(ask)) = (choice, ask) else {
                    return vec![];
                };
                let Some(event) = found(self, &ask.event) else {
                    return vec![];
                };
                let steps = rsvp_steps(&event, ask.interested, series);
                if steps.is_empty() || self.state.preview {
                    return vec![];
                }
                self.edit_events(|dialog| dialog.marking = Some(ask.event.clone()));
                EventsCommand::Rsvp {
                    guild,
                    event: ask.event,
                    steps,
                }
            }
            EventsAction::Users(event) => {
                self.edit_events(|dialog| {
                    dialog.page = EventsPage::Users {
                        event: event.clone(),
                        people: None,
                    };
                    dialog.error = None;
                });
                EventsCommand::Users { guild, event }
            }
            EventsAction::New => {
                // The answer to a change on its way puts the list back, and
                // would take the form with it.
                let busy = self
                    .state
                    .events_dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.busy);
                if busy || !self.may_create_events(&server) {
                    return vec![];
                }
                let form = new_form(chrono::Utc::now().timestamp());
                self.edit_events(|dialog| {
                    dialog.page = EventsPage::Form(Box::new(form));
                    dialog.error = None;
                });
                return vec![];
            }
            EventsAction::Edit(_) if dialog.busy => return vec![],
            EventsAction::Edit(id) => {
                let Some(event) =
                    found(self, &id).filter(|event| self.may_manage_event(&server, event))
                else {
                    return vec![];
                };
                self.edit_events(|dialog| {
                    dialog.page = EventsPage::Form(Box::new(form_of(&event)));
                    dialog.calendar = None;
                    dialog.error = None;
                });
                return vec![];
            }
            EventsAction::Field(field) => {
                // A Stage event takes a stage and a voice one doesn't: a
                // channel of the other kind goes with the kind it was for.
                let misfit = if let EventField::Kind(kind) = &field
                    && *kind != EVENT_EXTERNAL
                    && let EventsPage::Form(form) = &dialog.page
                    && !form.started
                    && let Some(chosen) = &form.room
                {
                    self.state.rooms.iter().any(|room| {
                        room.id == *chosen
                            && (room.mark.kind == crate::chat::MarkKind::Stage)
                                != (*kind == EVENT_STAGE)
                    })
                } else {
                    false
                };
                self.edit_events(|dialog| {
                    if let EventsPage::Form(form) = &mut dialog.page {
                        if misfit {
                            form.room = None;
                        }
                        form.set(field);
                        form.written = true;
                        dialog.error = None;
                    }
                });
                return vec![];
            }
            EventsAction::Save => {
                let EventsPage::Form(form) = &dialog.page else {
                    return vec![];
                };
                if dialog.busy {
                    return vec![];
                }
                if let Some(original) = form.occurrence {
                    let times = match form.times() {
                        Ok(times) => times,
                        Err(error) => {
                            self.edit_events(|dialog| dialog.error = Some(error.to_owned()));
                            return vec![];
                        }
                    };
                    let event = form.editing.clone().unwrap_or_default();
                    if self.state.preview {
                        return vec![];
                    }
                    let ask = self.keep_event_sent();
                    return vec![Effect::Backend(Command::Discord(DiscordCommand::Events(
                        EventsCommand::Occurrence {
                            guild,
                            event,
                            original,
                            change: Some(OccurrenceChange {
                                canceled: false,
                                start: Some(times.0),
                                end: times.1,
                            }),
                            ask,
                        },
                    )))];
                }
                let draft = match form.draft(chrono::Utc::now().timestamp()) {
                    Ok(draft) => draft,
                    Err(error) => {
                        self.edit_events(|dialog| dialog.error = Some(error.to_owned()));
                        return vec![];
                    }
                };
                // "Edit all Events in this Series" asks first.
                if form.series && !form.confirming {
                    self.edit_events(|dialog| {
                        if let EventsPage::Form(form) = &mut dialog.page {
                            form.confirming = true;
                        }
                    });
                    return vec![];
                }
                let event = form.editing.clone();
                if self.state.preview {
                    return vec![];
                }
                let ask = self.keep_event_sent();
                EventsCommand::Save {
                    guild,
                    event,
                    draft: Box::new(draft),
                    ask,
                }
            }
            EventsAction::Start(id) | EventsAction::End(id) | EventsAction::Cancel(id)
                if dialog.busy
                    || found(self, &id)
                        .is_none_or(|event| !self.may_manage_event(&server, &event)) =>
            {
                return vec![];
            }
            EventsAction::Start(event) => self.event_status(guild, event, 2),
            EventsAction::End(event) => {
                if found(self, &event).is_some_and(|known| known.kind == EVENT_EXTERNAL) {
                    self.edit_events(|dialog| {
                        dialog.page = EventsPage::End(event);
                        dialog.error = None;
                    });
                    return vec![];
                }
                self.event_status(guild, event, 3)
            }
            EventsAction::Cancel(event) => {
                self.edit_events(|dialog| {
                    dialog.page = EventsPage::Cancel {
                        event,
                        occurrence: None,
                    };
                    dialog.error = None;
                });
                return vec![];
            }
            EventsAction::AskDelete(id) => {
                if found(self, &id).is_some_and(|event| self.may_manage_event(&server, &event)) {
                    self.edit_events(|dialog| {
                        dialog.page = EventsPage::Delete(id.clone());
                        dialog.error = None;
                    });
                }
                return vec![];
            }
            EventsAction::Delete => {
                let EventsPage::Delete(event) = dialog.page.clone() else {
                    return vec![];
                };
                if dialog.busy {
                    return vec![];
                }
                let ask = self.dialog_sends();
                EventsCommand::Delete { guild, event, ask }
            }
        };
        if self.state.preview {
            self.edit_events(|dialog| dialog.busy = false);
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Events(
            command,
        )))]
    }

    /// The prompt Discord shows an event's host in the channel list: their
    /// soonest event in a channel that hasn't started, from
    /// [`EVENT_UPCOMING`] before its start (`now` in Unix seconds), and
    /// whether its time has come ("Start Event") or not yet ("Upcoming
    /// Event"). An event somewhere else starts by itself.
    pub fn event_prompt(&self, server: &str, now: i64) -> Option<(&ServerEvent, bool)> {
        self.server_events(server)
            .iter()
            .filter(|event| {
                !event.active
                    && event.kind != EVENT_EXTERNAL
                    && now >= event.start - EVENT_UPCOMING
                    && !self
                        .state
                        .event_prompts_dismissed
                        .iter()
                        .any(|(id, start)| *id == event.id && *start == event.start)
                    && self.may_manage_event(server, event)
            })
            .min_by_key(|event| event.start)
            .map(|event| (event, now >= event.start))
    }

    fn start_from_prompt(&mut self, server: &str, event: String) -> Vec<Effect> {
        let startable = self
            .server_events(server)
            .iter()
            .find(|known| {
                known.id == event && !known.active && self.may_manage_event(server, known)
            })
            .map(|known| (event.clone(), known.start));
        // The prompt stays until the gateway says it started: a second press
        // meanwhile asks nothing more.
        if startable.is_none() || startable == self.state.event_starting || self.state.preview {
            return vec![];
        }
        self.state.event_starting = startable;
        let guild = server.strip_prefix("discord:").unwrap_or(server).to_owned();
        self.event_asks += 1;
        self.event_start_ask = self.event_asks;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Events(
            EventsCommand::Status {
                guild,
                event,
                status: 2,
                ask: self.event_asks,
            },
        )))]
    }

    /// The event under way in the voice or stage channel this account is
    /// in, when it may end it: what leaving asks about.
    pub(super) fn ask_end_event(&mut self) -> bool {
        if self.state.end_event.is_some()
            || self.state.voice.phase != crate::voice::Phase::Connected
        {
            return false;
        }
        let Some(room) = self.state.voice.room.as_deref() else {
            return false;
        };
        let ask = self.state.servers.iter().find_map(|server| {
            server
                .events
                .iter()
                .find(|event| {
                    event.active
                        && event.room.as_deref() == Some(room)
                        // End Stage ends it, though its update isn't here.
                        && self.ended_event.as_ref() != Some(&event.id)
                        && self.may_manage_event(&server.id, event)
                })
                .map(|event| EndEventAsk {
                    server: server.id.clone(),
                    event: event.id.clone(),
                })
        });
        let asked = ask.is_some();
        self.state.end_event = ask;
        asked
    }

    /// The stage of an event under way shows, joined unless the call is
    /// already on it, and the dialog closes.
    fn go_to_event_stage(&mut self, event: &str) -> Vec<Effect> {
        let room = self
            .state
            .servers
            .iter()
            .flat_map(|server| server.events.iter())
            .find(|known| known.id == event && known.active && known.kind == EVENT_STAGE)
            .and_then(|known| known.room.clone());
        let Some(room) = room else {
            return vec![];
        };
        let mut effects = self.events_action(EventsAction::Close);
        effects.extend(self.open(room.clone(), false));
        effects.extend(self.request_join_voice(room));
        effects
    }

    fn end_on_leave(&mut self, choice: Option<bool>) -> Vec<Effect> {
        let (Some(end), Some(ask)) = (choice, self.state.end_event.take()) else {
            self.state.end_event = None;
            return vec![];
        };
        let mut effects = Vec::new();
        if end && !self.state.preview {
            let guild = ask.server.strip_prefix("discord:").unwrap_or(&ask.server);
            self.event_asks += 1;
            effects.push(Effect::Backend(Command::Discord(DiscordCommand::Events(
                EventsCommand::Status {
                    guild: guild.to_owned(),
                    event: ask.event,
                    status: 3,
                    ask: self.event_asks,
                },
            ))));
        }
        effects.extend(self.voice_command_quietly(crate::voice::Command::Leave));
        effects
    }

    /// The events this account awaits, by server and id: those it's
    /// interested in that haven't started.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn awaited_events(&self) -> Vec<(String, String)> {
        self.state
            .servers
            .iter()
            .flat_map(|server| {
                server
                    .events
                    .iter()
                    .filter(|event| !event.active && event.interested_here())
                    .map(|event| (server.id.clone(), event.id.clone()))
            })
            .collect()
    }

    /// Tells of each awaited event that started, as Discord's "Your event
    /// is starting in {server}": "\"{topic}\" with {host}. Join in!" for
    /// one in a channel, "\"{topic}\". Join in!" otherwise. Do Not
    /// Disturb keeps them quiet.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn started_events(&self, awaited: &[(String, String)]) -> Vec<Effect> {
        if awaited.is_empty() || self.state.do_not_disturb() {
            return vec![];
        }
        awaited
            .iter()
            .filter_map(|(server, id)| {
                let known = self
                    .state
                    .servers
                    .iter()
                    .find(|known| &known.id == server)?;
                let event = known
                    .events
                    .iter()
                    .find(|event| &event.id == id && event.active)?;
                let body = match (&event.creator, event.kind) {
                    (Some(host), kind) if kind != EVENT_EXTERNAL => {
                        format!("\"{}\" with {host}. Join in!", event.name)
                    }
                    _ => format!("\"{}\". Join in!", event.name),
                };
                Some(Effect::Notify(crate::chat::Alert {
                    room: event.room.clone().unwrap_or_else(|| server.clone()),
                    title: format!("Your event is starting in {}", known.name),
                    body,
                    picture: event
                        .cover
                        .as_ref()
                        .and_then(|cover| self.state.pictures.get(cover).cloned()),
                    call: false,
                    mention: false,
                    relationship: false,
                    friend: None,
                    event: true,
                    notice: None,
                    english_body: false,
                }))
            })
            .collect()
    }

    fn event_status(&mut self, guild: String, event: String, status: u8) -> EventsCommand {
        let ask = self.dialog_sends();
        EventsCommand::Status {
            guild,
            event,
            status,
            ask,
        }
    }

    /// The dialog sends a change and waits for its answer, whose number this
    /// is.
    fn dialog_sends(&mut self) -> u64 {
        self.event_asks += 1;
        let ask = self.event_asks;
        self.edit_events(|dialog| {
            dialog.busy = true;
            dialog.ask = ask;
            dialog.error = None;
        });
        ask
    }

    fn edit_events(&mut self, change: impl FnOnce(&mut EventsDialog)) {
        if let Some(dialog) = self.state.events_dialog.as_mut() {
            change(dialog);
        }
    }

    /// The form showing goes to Discord, and is kept until it's taken; its
    /// number.
    fn keep_event_sent(&mut self) -> u64 {
        let ask = self.dialog_sends();
        if let Some(dialog) = &self.state.events_dialog
            && let EventsPage::Form(form) = &dialog.page
        {
            let sent = &mut self.state.event_sent;
            sent.push(EventSent {
                server: dialog.server.clone(),
                ask,
                form: form.clone(),
                refused: None,
            });
            let over = sent.len().saturating_sub(MOST_SENT);
            sent.drain(..over);
        }
        ask
    }

    /// The change numbered `ask` wasn't taken, for `error`. An event's form
    /// may still show, waiting for it; closed or left since, it's kept for
    /// [`Self::show_refused`].
    fn event_refused(&mut self, ask: u64, error: &str) {
        let sent = &mut self.state.event_sent;
        let Some(at) = sent
            .iter()
            .position(|sent| sent.ask == ask && sent.refused.is_none())
        else {
            return;
        };
        let showing = self.state.events_dialog.as_ref().is_some_and(|dialog| {
            dialog.server == sent[at].server
                && dialog.busy
                && dialog.ask == ask
                && matches!(dialog.page, EventsPage::Form(_))
        });
        if showing {
            sent.remove(at);
        } else {
            sent[at].refused = Some(error.to_owned());
        }
    }

    /// Shows the oldest event Discord refused of the open dialog's server
    /// again, over the pages a form leaves for; its number. One waits while
    /// another form shows or a change is on its way, whose answer changes
    /// the page.
    pub(super) fn show_refused(&mut self) -> Option<u64> {
        let dialog = self.state.events_dialog.as_mut()?;
        if dialog.busy || !matches!(dialog.page, EventsPage::List | EventsPage::Series(_)) {
            return None;
        }
        let at = self
            .state
            .event_sent
            .iter()
            .position(|sent| sent.refused.is_some() && sent.server == dialog.server)?;
        let sent = self.state.event_sent.remove(at);
        dialog.bring_back(sent.form, sent.refused.unwrap_or_default());
        Some(sent.ask)
    }

    /// No answer can come any more to the events sent.
    pub(super) fn event_sent_stopped(&mut self) {
        let waiting: Vec<u64> = self
            .state
            .event_sent
            .iter()
            .filter(|sent| sent.refused.is_none())
            .map(|sent| sent.ask)
            .collect();
        for ask in waiting {
            self.event_refused(ask, STOPPED);
        }
    }

    /// Discord answered the change numbered `ask`: only what asked for it
    /// takes the answer.
    fn event_changed(&mut self, guild: &str, ask: u64, result: Result<(), String>) {
        match &result {
            Ok(()) => self.state.event_sent.retain(|sent| sent.ask != ask),
            Err(error) => {
                self.event_refused(ask, error);
                // Start Event in the channel list can be pressed again.
                if ask == self.event_start_ask {
                    self.state.event_starting = None;
                }
            }
        }
        let asked = self
            .state
            .events_dialog
            .as_mut()
            .filter(|dialog| dialog.busy && dialog.ask == ask && dialog.guild() == guild);
        let own = asked.is_some();
        if let Some(dialog) = asked {
            dialog.busy = false;
            match &result {
                Ok(()) => {
                    // One occurrence's change goes back to its series.
                    dialog.page = match std::mem::replace(&mut dialog.page, EventsPage::List) {
                        EventsPage::Series(event) => EventsPage::Series(event),
                        EventsPage::Form(form) if form.occurrence.is_some() => {
                            EventsPage::Series(form.editing.clone().unwrap_or_default())
                        }
                        EventsPage::Cancel {
                            event,
                            occurrence: Some(_),
                        } => EventsPage::Series(event),
                        _ => EventsPage::List,
                    };
                    dialog.error = None;
                }
                Err(error) => dialog.error = Some(error.clone()),
            }
        }
        let shown = self.show_refused();
        // Asked from the channel list, on leaving a call, or in a dialog
        // closed since: no dialog says it.
        if let Err(error) = result
            && !own
            && shown != Some(ask)
        {
            self.state.notice = Some(error);
        }
    }

    /// Opens the dialog on a server's list, or on the event Discord refused
    /// since it was closed, and asks Discord for the counts and this
    /// account's interest.
    fn open_events(&mut self, server: String) -> Vec<Effect> {
        if !self.state.discord_online && !self.state.preview {
            return vec![];
        }
        let dialog = EventsDialog {
            server,
            page: EventsPage::List,
            loading: !self.state.preview,
            busy: false,
            ask: 0,
            marking: None,
            rsvp: None,
            error: None,
            calendar: None,
        };
        let guild = dialog.guild().to_owned();
        self.state.events_dialog = Some(dialog);
        self.show_refused();
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Events(
            EventsCommand::Load { guild },
        )))]
    }

    pub(super) fn events_answered(&mut self, answer: EventsAnswer) -> Vec<Effect> {
        let answer = match answer {
            EventsAnswer::Changed {
                guild, ask, result, ..
            } => {
                self.event_changed(&guild, ask, result);
                return vec![];
            }
            answer => answer,
        };
        let Some(dialog) = self.state.events_dialog.as_mut() else {
            return vec![];
        };
        match answer {
            EventsAnswer::Loaded { guild, result } if guild == dialog.guild() => {
                dialog.loading = false;
                if let Err(error) = result {
                    dialog.error = Some(error);
                }
            }
            EventsAnswer::Users { event, result } => {
                if let EventsPage::Users {
                    event: shown,
                    people,
                } = &mut dialog.page
                    && *shown == event
                {
                    match result {
                        Ok(found) => *people = Some(found),
                        Err(error) => dialog.error = Some(error),
                    }
                }
            }
            EventsAnswer::Rsvp { event, result } => {
                if dialog.marking.as_deref() == Some(event.as_str()) {
                    dialog.marking = None;
                }
                if let Err(error) = result {
                    dialog.error = Some(error);
                }
            }
            EventsAnswer::Loaded { .. } | EventsAnswer::Changed { .. } => {}
        }
        vec![]
    }

    /// Discord answered an Interested button the dialog pressed; the
    /// server's events learn the change from the gateway.
    pub(super) fn events_interest_answered(&mut self, event: &str, result: &Result<(), String>) {
        self.edit_events(|dialog| {
            if dialog.marking.as_deref() == Some(event) {
                dialog.marking = None;
                if let Err(error) = result {
                    dialog.error = Some(error.clone());
                }
            }
        });
    }
}

/// What answering a recurring event's RSVP picker sends: interested or
/// not, in all events of its series or only the occurrence it shows. An
/// occurrence's own answer goes when the series' answer covers it.
fn rsvp_steps(event: &ServerEvent, interested: bool, series: bool) -> Vec<RsvpStep> {
    let occurrence = |answer| RsvpStep::Occurrence {
        id: event.occurrence_id(),
        answer,
    };
    let mut steps = Vec::new();
    if series {
        if event.mine != interested {
            steps.push(RsvpStep::Series(interested));
        }
        if event.occurrence.is_some() {
            steps.push(occurrence(None));
        }
    } else if event.interested_here() != interested {
        // Following the series again where it says the same.
        steps.push(occurrence(if event.mine == interested {
            None
        } else {
            Some(interested)
        }));
    }
    steps
}

/// The event as its link's dialog would show it, for the Interested
/// button's command.
fn preview_of(guild: &str, event: &ServerEvent) -> EventPreview {
    EventPreview {
        event: event.id.clone(),
        guild: guild.to_owned(),
        name: event.name.clone(),
        description: event.description.clone(),
        starts_at: u64::try_from(event.start).unwrap_or_default(),
        ends_at: event.end.and_then(|end| u64::try_from(end).ok()),
        room: event.room.clone(),
        location: event.location.clone(),
        creator: event.creator.clone(),
        interested_count: Some(event.interested),
        active: event.active,
        over: false,
        interested: event.mine,
    }
}

/// A new event's form: in a voice channel, starting at the next full hour.
fn new_form(now: i64) -> EventForm {
    let start = (now / 3600 + 1) * 3600;
    let (start_date, start_time) = local_date_time(start);
    EventForm {
        kind: EVENT_VOICE,
        start_date,
        start_time,
        ..EventForm::default()
    }
}

/// The form for changing an event, filled with what it is.
fn form_of(event: &ServerEvent) -> EventForm {
    let (start_date, start_time) = local_date_time(event.start);
    let (end_date, end_time) = event.end.map(local_date_time).unwrap_or_default();
    EventForm {
        editing: Some(event.id.clone()),
        kind: event.kind,
        room: event.room.clone(),
        location: event.location.clone().unwrap_or_default(),
        name: event.name.clone(),
        description: event.description.clone().unwrap_or_default(),
        start_date,
        start_time,
        end_date,
        end_time,
        cover: None,
        has_cover: event.cover.is_some(),
        repeat: event.repeat,
        series: event.repeat != EventRepeat::Never,
        started: event.active,
        was: Some((event.repeat, event.start)),
        ..EventForm::default()
    }
}

impl EventForm {
    fn set(&mut self, field: EventField) {
        let cut = |text: String, limit: usize| text.chars().take(limit).collect::<String>();
        match field {
            EventField::Kind(_) if self.started => {}
            EventField::Kind(kind) => self.kind = kind,
            EventField::Room(room) => self.room = Some(room),
            EventField::Location(location) => self.location = cut(location, EVENT_LOCATION_LIMIT),
            EventField::Name(name) => self.name = cut(name, EVENT_NAME_LIMIT),
            EventField::Description(text) => self.description = cut(text, EVENT_DESCRIPTION_LIMIT),
            EventField::StartDate(date) => self.start_date = date,
            EventField::StartTime(time) => self.start_time = time,
            EventField::EndDate(date) => self.end_date = date,
            EventField::EndTime(time) => self.end_time = time,
            EventField::Cover(cover) => self.cover = cover,
            EventField::Repeat(repeat) => self.repeat = repeat,
        }
    }

    /// Event Frequency's words for a repeat, in Discord's, by the start's
    /// day as written (today's while it isn't a date).
    pub fn repeat_words(&self, repeat: EventRepeat) -> String {
        use chrono::Datelike;
        let day = chrono::NaiveDate::parse_from_str(self.start_date.trim(), "%Y-%m-%d")
            .unwrap_or_else(|_| chrono::Local::now().date_naive());
        let weekday = day.format("%A");
        let nth = ["first", "second", "third", "fourth", "fifth"][(day.day0() / 7) as usize];
        match repeat {
            EventRepeat::Never => "Does not repeat".into(),
            EventRepeat::Weekly => format!("Weekly on {weekday}"),
            EventRepeat::EveryOtherWeek => format!("Every other {weekday}"),
            EventRepeat::Monthly => format!("Monthly on the {nth} {weekday}"),
            EventRepeat::Yearly => format!("Annually on {}", day.format("%B %-d")),
            EventRepeat::Daily => "Every day".into(),
            EventRepeat::Weekdays => "Every weekday (Monday to Friday)".into(),
            EventRepeat::Weekends => "Every weekend (Saturday and Sunday)".into(),
        }
    }

    /// What the form makes, or what's missing in Discord's words: a
    /// channel for an event in one, a location and an end for one
    /// elsewhere, a topic, and a start in the future (`now` in Unix
    /// seconds) for a new event, with an end after it.
    pub fn draft(&self, now: i64) -> Result<EventDraft, &'static str> {
        if let Some(error) = self.place_error() {
            return Err(error);
        }
        let external = self.kind == EVENT_EXTERNAL;
        let channel = if external {
            None
        } else {
            let room = self
                .room
                .as_deref()
                .ok_or("Choose a channel for the event.")?;
            Some(room.rsplit(':').next().unwrap_or(room).to_owned())
        };
        if external && self.location.trim().is_empty() {
            return Err("Enter a location for the event.");
        }
        if self.name.trim().is_empty() {
            return Err("Give the event a topic.");
        }
        let start = local_seconds(&self.start_date, &self.start_time)
            .ok_or("Write the start date as YYYY-MM-DD and the time as HH:MM.")?;
        if self.editing.is_none() && start <= now {
            return Err("The start time must be in the future.");
        }
        let end = if self.end_date.trim().is_empty() && self.end_time.trim().is_empty() {
            None
        } else {
            Some(
                local_seconds(&self.end_date, &self.end_time)
                    .ok_or("Write the end date as YYYY-MM-DD and the time as HH:MM.")?,
            )
        };
        if external && end.is_none() {
            return Err("An event somewhere else needs an end time.");
        }
        if end.is_some_and(|end| end <= start) {
            return Err("The end time must be after the start time.");
        }
        Ok(EventDraft {
            kind: self.kind,
            channel,
            location: external.then(|| self.location.trim().to_owned()),
            name: self.name.trim().to_owned(),
            description: self.description.trim().to_owned(),
            start,
            end,
            cover: self.cover.clone(),
            repeat: self.repeat,
            keep_repeat: self.keeps_repeat(start),
        })
    }

    /// Whether saving leaves the event's own repeat rule alone: neither how
    /// it repeats nor its start changed. A rule Event Frequency doesn't
    /// offer would be made another, and one it can't read (as Does not
    /// repeat) would end the series, so that one stays with a new start too.
    fn keeps_repeat(&self, start: i64) -> bool {
        self.was.is_some_and(|(repeat, began)| {
            self.repeat == repeat
                && (repeat == EventRepeat::Never
                    || start == began
                    || local_date_time(began) == local_date_time(start))
        })
    }
}

impl EventForm {
    /// What the Location step lacks: a channel for an event in one, a
    /// location for one elsewhere.
    pub fn place_error(&self) -> Option<&'static str> {
        if self.kind == EVENT_EXTERNAL {
            self.location
                .trim()
                .is_empty()
                .then_some("Enter a location for the event.")
        } else {
            self.room
                .is_none()
                .then_some("Choose a channel for the event.")
        }
    }

    /// "Edit this Event"'s times, start and end in Unix seconds, or what's
    /// wrong with them.
    pub fn times(&self) -> Result<(i64, Option<i64>), &'static str> {
        let start = local_seconds(&self.start_date, &self.start_time)
            .ok_or("Write the start date as YYYY-MM-DD and the time as HH:MM.")?;
        let end = if self.end_date.trim().is_empty() && self.end_time.trim().is_empty() {
            None
        } else {
            Some(
                local_seconds(&self.end_date, &self.end_time)
                    .ok_or("Write the end date as YYYY-MM-DD and the time as HH:MM.")?,
            )
        };
        if end.is_some_and(|end| end <= start) {
            return Err("The end time must be after the start time.");
        }
        Ok((start, end))
    }
}

/// Unix seconds as a date and a time on this computer's clock.
pub fn local_date_time(seconds: i64) -> (String, String) {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(seconds, 0).single() {
        Some(time) => (
            time.format("%Y-%m-%d").to_string(),
            time.format("%H:%M").to_string(),
        ),
        None => (String::new(), String::new()),
    }
}

/// A date and a time on this computer's clock in Unix seconds.
pub(super) fn local_seconds(date: &str, time: &str) -> Option<i64> {
    use chrono::TimeZone;
    let date = chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let time = chrono::NaiveTime::parse_from_str(time.trim(), "%H:%M").ok()?;
    chrono::Local
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .map(|time| time.timestamp())
}

/// The moment a date and a time on this computer's clock name, for something
/// to come after `now`, both in Unix milliseconds. An hour that comes twice,
/// as summer time ends, is the first still to come; one skipped as it starts
/// is an hour on, as the clocks are.
pub(super) fn local_ms_after(date: &str, time: &str, now: u64) -> Option<u64> {
    use chrono::TimeZone;
    let date = chrono::NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let time = chrono::NaiveTime::parse_from_str(time.trim(), "%H:%M").ok()?;
    let now = i64::try_from(now).unwrap_or(i64::MAX);
    let named = |at: chrono::NaiveDateTime| {
        let first = chrono::Local.from_local_datetime(&at).earliest();
        let last = chrono::Local.from_local_datetime(&at).latest();
        still_to_come(
            first.map(|at| at.timestamp_millis()),
            last.map(|at| at.timestamp_millis()),
            now,
        )
    };
    let at = date.and_time(time);
    let skipped = || named(at.checked_add_signed(chrono::Duration::hours(1))?);
    named(at)
        .or_else(skipped)
        .and_then(|at| u64::try_from(at).ok())
}

/// Of the `first` and `last` moments a local time names, one but for the hour
/// that comes twice, the first after `now`, else the last.
fn still_to_come(first: Option<i64>, last: Option<i64>, now: i64) -> Option<i64> {
    first.filter(|at| *at > now).or(last)
}

/// `ms` without its seconds, as a time chosen to the minute.
pub(super) fn whole_minute(ms: u64) -> u64 {
    ms - ms % 60_000
}

#[cfg(test)]
mod clock_tests {
    use super::*;

    #[test]
    fn an_hour_that_comes_twice_is_the_one_still_to_come() {
        let (first, last) = (Some(1_000), Some(3_601_000));
        assert_eq!(still_to_come(first, last, 0), first);
        assert_eq!(still_to_come(first, last, 1_000), last, "the first went by");
        assert_eq!(still_to_come(first, first, 9_000), first, "gone by");
        assert_eq!(still_to_come(None, None, 0), None);
    }

    #[test]
    fn a_local_time_reads_back_as_the_moment_it_was_written_from() {
        let now = crate::clock::now_ms();
        let at = whole_minute(now + 3 * 24 * 3_600_000);
        let (date, time) = local_date_time(i64::try_from(at / 1000).unwrap());
        let read = local_ms_after(&date, &time, now).unwrap();
        // An hour apart at most, where that hour comes twice.
        assert!(read == at || read.abs_diff(at) == 3_600_000);
        assert_eq!(local_ms_after("someday", &time, now), None);
        assert_eq!(local_ms_after(&date, "nine", now), None);
    }
}
