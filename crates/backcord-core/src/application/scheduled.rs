//! Scheduled Messages, in Extra Features: a message written now that goes
//! by itself at a time chosen, in the Discord channel or DM it was written
//! in. The composer's calendar button opens Schedule Message over the window
//! with what's written: a time as a day and an hour of this computer's
//! clock, or one of a few delays, and whether it goes silently. The queue is
//! kept on this computer, encrypted for the login as the drafts are, so it
//! outlives a restart; what came due while BACKCORD was closed isn't sent
//! by itself: the window asks first, each to send or to throw away. See
//! "Scheduled Messages" in docs/client/writing.md.

use super::*;

/// A message waiting for its time, as it's kept on disk.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScheduledMessage {
    pub id: u64,
    /// The room it goes in, and its name as it was scheduled, which the
    /// list shows.
    pub room: String,
    #[serde(default)]
    pub place: String,
    pub text: String,
    /// It notifies nobody, as `@silent` does.
    #[serde(default)]
    pub silent: bool,
    /// When it goes, in Unix milliseconds.
    pub due_ms: u64,
}

/// Schedule Message's dialog: a new message, or one waiting, edited.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScheduleDialog {
    /// The waiting message it changes, by id; none for a new one.
    pub editing: Option<u64>,
    pub room: String,
    pub place: String,
    pub text: String,
    /// `YYYY-MM-DD` and `HH:MM`, on this computer's clock.
    pub date: String,
    pub time: String,
    pub silent: bool,
    /// What's wrong, after Schedule.
    pub error: Option<&'static str>,
}

/// The queue, the dialog and what was missed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scheduled {
    /// Waiting, the soonest first.
    pub list: Vec<ScheduledMessage>,
    pub dialog: Option<ScheduleDialog>,
    /// Those whose time passed while BACKCORD was closed, by id: they wait
    /// until the person sends them or throws them away.
    pub missed: Vec<u64>,
    /// The window asks about those missed: from the start that found them
    /// until Later; they stay listed in the plug-in's settings meanwhile.
    pub asking: bool,
    /// Read from disk since Discord connected.
    loaded: bool,
    /// The one sent and not answered for yet, by id, and its room: it stays
    /// listed, and kept on disk, until Discord took it. It used to leave
    /// the queue as it went, and one Discord refused was gone.
    in_flight: Option<(u64, String)>,
}

/// What's done to scheduled messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleAction {
    /// The composer's button: the dialog, with what's written in the open
    /// room.
    Open,
    /// A waiting message's Edit, by id.
    Edit(u64),
    /// The dialog's fields, a delay chosen (in minutes from now), Schedule
    /// and Cancel.
    Text(String),
    Date(String),
    Time(String),
    Silent(bool),
    In(u32),
    Set,
    Close,
    /// A waiting message's Cancel, by id.
    Remove(u64),
    /// Time passed: what's due goes, one at a time.
    Due,
    /// Those missed: one, or all, sent now, or thrown away.
    SendMissed(Option<u64>),
    DropMissed(Option<u64>),
    /// The question about those missed put off: they wait, unsent.
    Later,
}

/// The delays the dialog offers, in minutes.
pub const SCHEDULE_DELAYS: [u32; 5] = [5, 30, 60, 180, 24 * 60];

impl ScheduledMessage {
    /// When it goes, as a day and a time on this computer's clock.
    pub fn when(&self) -> String {
        let (date, time) = local_at(self.due_ms);
        format!("{date} {time}")
    }
}

impl Scheduled {
    /// The soonest a message waiting (and not missed) goes, in Unix
    /// milliseconds, which the window's clock follows.
    pub fn next_due(&self) -> Option<u64> {
        self.list
            .iter()
            .filter(|message| !self.missed.contains(&message.id))
            .map(|message| message.due_ms)
            .min()
    }

    /// Those whose time passed while BACKCORD was closed.
    pub fn missed(&self) -> impl Iterator<Item = &ScheduledMessage> {
        self.list
            .iter()
            .filter(|message| self.missed.contains(&message.id))
    }

    /// The queue as read from disk at `now`: those already due are missed.
    fn loaded(&mut self, mut list: Vec<ScheduledMessage>, now: u64) {
        list.sort_by_key(|message| message.due_ms);
        self.missed = list
            .iter()
            .filter(|message| message.due_ms <= now)
            .map(|message| message.id)
            .collect();
        self.asking = !self.missed.is_empty();
        self.list = list;
        self.loaded = true;
    }
}

impl Application {
    /// Reads the queue the first time Discord is connected.
    pub(super) fn load_scheduled(&mut self) {
        if self.state.scheduled.loaded || self.state.preview || !self.state.discord_online {
            return;
        }
        #[cfg(feature = "discord")]
        let list: Vec<ScheduledMessage> =
            backcord_discord::cache::scheduled_messages().unwrap_or_default();
        #[cfg(not(feature = "discord"))]
        let list = Vec::new();
        self.state.scheduled.loaded(list, crate::clock::now_ms());
    }

    /// Keeps the queue on disk, encrypted for the login; none deletes it.
    fn keep_scheduled(&self) {
        if self.state.preview {
            return;
        }
        #[cfg(feature = "discord")]
        {
            let list = &self.state.scheduled.list;
            backcord_discord::cache::keep_scheduled_messages((!list.is_empty()).then_some(list));
        }
    }

    pub(super) fn schedule_action(&mut self, action: ScheduleAction) -> Vec<Effect> {
        let now = crate::clock::now_ms();
        let scheduled = &mut self.state.scheduled;
        match action {
            ScheduleAction::Open => {
                let Some(room) = self.state.selected.clone() else {
                    return vec![];
                };
                if Network::of(&room) != Network::Discord || !self.state.can_write_in(&room) {
                    return vec![];
                }
                let place = self
                    .state
                    .rooms
                    .iter()
                    .find(|listed| listed.id == room)
                    .map(|listed| listed.name.clone())
                    .unwrap_or_default();
                let (date, time) = local_at(now + 60 * 60_000);
                self.state.scheduled.dialog = Some(ScheduleDialog {
                    editing: None,
                    text: self.state.draft().to_owned(),
                    room,
                    place,
                    date,
                    time,
                    silent: self.state.silent_send,
                    error: None,
                });
                vec![]
            }
            ScheduleAction::Edit(id) => {
                if let Some(message) = scheduled.list.iter().find(|message| message.id == id) {
                    let (date, time) = local_at(message.due_ms.max(now));
                    scheduled.dialog = Some(ScheduleDialog {
                        editing: Some(id),
                        room: message.room.clone(),
                        place: message.place.clone(),
                        text: message.text.clone(),
                        date,
                        time,
                        silent: message.silent,
                        error: None,
                    });
                }
                vec![]
            }
            ScheduleAction::Text(text) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.text = text;
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Date(date) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.date = date;
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Time(time) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.time = time;
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Silent(silent) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    dialog.silent = silent;
                }
                vec![]
            }
            ScheduleAction::In(minutes) => {
                if let Some(dialog) = &mut scheduled.dialog {
                    (dialog.date, dialog.time) = local_at(now + u64::from(minutes) * 60_000);
                    dialog.error = None;
                }
                vec![]
            }
            ScheduleAction::Set => self.schedule_set(now),
            ScheduleAction::Close => {
                scheduled.dialog = None;
                vec![]
            }
            ScheduleAction::Remove(id) => {
                scheduled.list.retain(|message| message.id != id);
                scheduled.missed.retain(|missed| *missed != id);
                if scheduled
                    .dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.editing == Some(id))
                {
                    scheduled.dialog = None;
                }
                self.keep_scheduled();
                vec![]
            }
            ScheduleAction::Due => self.send_scheduled(now),
            // Sent: no longer missed, they go as the next ones due do.
            ScheduleAction::SendMissed(id) => {
                scheduled
                    .missed
                    .retain(|missed| id.is_some_and(|id| id != *missed));
                self.send_scheduled(now)
            }
            ScheduleAction::Later => {
                scheduled.asking = false;
                vec![]
            }
            ScheduleAction::DropMissed(id) => {
                let dropped: Vec<u64> = scheduled
                    .missed
                    .iter()
                    .copied()
                    .filter(|missed| id.is_none_or(|id| id == *missed))
                    .collect();
                scheduled.missed.retain(|missed| !dropped.contains(missed));
                scheduled
                    .list
                    .retain(|message| !dropped.contains(&message.id));
                self.keep_scheduled();
                vec![]
            }
        }
    }

    /// Schedule: the dialog's message waits for its time, or a waiting one
    /// changes; one written in the composer leaves it.
    fn schedule_set(&mut self, now: u64) -> Vec<Effect> {
        let Some(dialog) = &mut self.state.scheduled.dialog else {
            return vec![];
        };
        let text = dialog.text.trim();
        if text.is_empty() {
            dialog.error = Some("Write a message to schedule.");
            return vec![];
        }
        let due = server_events::local_seconds(&dialog.date, &dialog.time)
            .and_then(|seconds| u64::try_from(seconds).ok())
            .map(|seconds| seconds * 1000);
        let due_ms = match due {
            None => {
                dialog.error = Some("Enter a date as YYYY-MM-DD and a time as HH:MM.");
                return vec![];
            }
            Some(due) if due <= now => {
                dialog.error = Some("Pick a time in the future.");
                return vec![];
            }
            Some(due) => due,
        };
        // A waiting message edited while it went, or after: saving queued
        // it again, and it went twice.
        let (list, in_flight) = (&self.state.scheduled.list, &self.state.scheduled.in_flight);
        let gone = dialog.editing.is_some_and(|id| {
            in_flight.as_ref().is_some_and(|(sent, _)| *sent == id)
                || !list.iter().any(|message| message.id == id)
        });
        if gone {
            dialog.error = Some("This message has already been sent.");
            return vec![];
        }
        let Some(dialog) = self.state.scheduled.dialog.take() else {
            return vec![];
        };
        let scheduled = &mut self.state.scheduled;
        let id = dialog.editing.unwrap_or_else(|| {
            scheduled
                .list
                .iter()
                .map(|message| message.id + 1)
                .max()
                .unwrap_or(1)
                .max(now)
        });
        scheduled.list.retain(|message| message.id != id);
        scheduled.missed.retain(|missed| *missed != id);
        let from_composer =
            dialog.editing.is_none() && self.state.drafts.get(&dialog.room) == Some(&dialog.text);
        scheduled.list.push(ScheduledMessage {
            id,
            text: dialog.text.trim().to_owned(),
            silent: dialog.silent,
            due_ms,
            place: dialog.place,
            room: dialog.room.clone(),
        });
        scheduled.list.sort_by_key(|message| message.due_ms);
        self.keep_scheduled();
        if from_composer {
            return self.set_draft_in(dialog.room, String::new());
        }
        vec![]
    }

    /// Sends the first message due by `now` that can go: not missed, in a
    /// room this account may still write in, on screen or not, while
    /// nothing else is being sent and Discord is connected. The rest go on
    /// the next ticks. It used to go only from the room's composer on
    /// screen, and waited, past its time, until the room was opened.
    fn send_scheduled(&mut self, now: u64) -> Vec<Effect> {
        if self.state.sending.is_some() || !(self.state.discord_online || self.state.preview) {
            return vec![];
        }
        let scheduled = &self.state.scheduled;
        let Some(at) = scheduled.list.iter().position(|message| {
            message.due_ms <= now
                && !scheduled.missed.contains(&message.id)
                && scheduled
                    .in_flight
                    .as_ref()
                    .is_none_or(|(sent, _)| *sent != message.id)
                && (self.state.can_write_in(&message.room)
                    || self.state.can_send_unopened(&message.room))
        }) else {
            return vec![];
        };
        let message = self.state.scheduled.list[at].clone();
        let text = if message.silent {
            format!("@silent {}", message.text)
        } else {
            message.text
        };
        // Whether it notifies was chosen as it was scheduled, which the
        // Silent Message Toggle lit now doesn't change.
        let toggle = std::mem::replace(&mut self.state.silent_send, false);
        let effects = self.send_reply_in(message.room.clone(), text);
        self.state.silent_send = toggle;
        let scheduled = &mut self.state.scheduled;
        if !self.state.preview && self.state.sending.as_ref() == Some(&message.room) {
            // It went: it leaves the queue once Discord took it.
            scheduled.in_flight = Some((message.id, message.room));
        } else if effects.is_empty() && !self.state.preview {
            // It couldn't go, as one too long for Discord without Split
            // Long Messages: the notice says why, and it waits among those
            // missed, to be sent again or thrown away, rather than lost.
            scheduled.missed.push(message.id);
            scheduled.asking = true;
        } else {
            // Done with at once: what a command made of it, or the
            // preview's message.
            scheduled.list.retain(|waiting| waiting.id != message.id);
            self.keep_scheduled();
        }
        effects
    }

    /// The backend's answer about a message sent in `room`: the scheduled
    /// one going there leaves the queue once Discord took it; one refused
    /// waits among those missed, for the person to send again or throw
    /// away, as one whose time passed while BACKCORD was closed does.
    pub(super) fn scheduled_result(&mut self, room: &str, sent: bool) {
        let scheduled = &mut self.state.scheduled;
        if scheduled
            .in_flight
            .as_ref()
            .is_none_or(|(_, sent_in)| sent_in != room)
        {
            return;
        }
        let Some((id, _)) = scheduled.in_flight.take() else {
            return;
        };
        if sent {
            scheduled.list.retain(|message| message.id != id);
        } else if scheduled.list.iter().any(|message| message.id == id) {
            scheduled.missed.push(id);
            scheduled.asking = true;
        }
        self.keep_scheduled();
    }

    /// The backend stopped with a scheduled message sent and not answered
    /// for: whether it went isn't known, so it waits among those missed
    /// rather than going twice by itself.
    pub(super) fn scheduled_unanswered(&mut self) {
        if let Some(room) = self
            .state
            .scheduled
            .in_flight
            .as_ref()
            .map(|(_, room)| room.clone())
        {
            self.scheduled_result(&room, false);
        }
    }
}

/// Unix milliseconds as a date and a time on this computer's clock.
fn local_at(ms: u64) -> (String, String) {
    server_events::local_date_time(i64::try_from(ms / 1000).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(id: u64, due_ms: u64) -> ScheduledMessage {
        ScheduledMessage {
            id,
            room: "discord:10:11".into(),
            place: "general".into(),
            text: format!("message {id}"),
            silent: false,
            due_ms,
        }
    }

    #[test]
    fn what_came_due_while_closed_is_missed_and_waits_to_be_asked() {
        let mut scheduled = Scheduled::default();
        scheduled.loaded(vec![waiting(2, 5_000), waiting(1, 1_000)], 2_000);
        assert_eq!(scheduled.list[0].id, 1, "the soonest first");
        assert_eq!(scheduled.missed, [1]);
        assert!(scheduled.asking, "the window asks about it");
        assert_eq!(
            scheduled.next_due(),
            Some(5_000),
            "the missed one isn't due"
        );
        assert_eq!(
            scheduled
                .missed()
                .map(|message| message.id)
                .collect::<Vec<_>>(),
            [1]
        );
    }
}
