//! Servers' scheduled events: what they hold, and what is asked and
//! answered about them.

/// A Discord server's scheduled event, as its events list shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ServerEvent {
    pub id: String,
    pub name: String,
    /// When it starts, and ends for one that says, in seconds since the
    /// epoch.
    pub start: i64,
    pub end: Option<i64>,
    /// Where it is, if it says.
    pub location: Option<String>,
    /// 1 a stage channel, 2 a voice channel, 3 somewhere else.
    pub kind: u8,
    /// The channel it's in, by its room id.
    pub room: Option<String>,
    /// Under way now.
    pub active: bool,
    pub interested: u64,
    /// This account is interested.
    pub mine: bool,
    pub description: Option<String>,
    /// Its cover picture's address.
    pub cover: Option<String>,
    /// Who made it: their Discord id, and their name when Discord gave it.
    pub creator_id: Option<String>,
    pub creator: Option<String>,
    pub repeat: EventRepeat,
    /// How many days UTC's calendar is ahead of the one its weekdays or
    /// weekends are of: -1, 0 or 1.
    pub repeat_shift: i8,
    /// This account's own answer for the occurrence a recurring event
    /// shows: interested in it alone, or not interested in it though in
    /// the series; none while it follows the series.
    pub occurrence: Option<bool>,
    /// The occurrences of a recurring one changed or skipped.
    pub exceptions: Vec<EventException>,
}

/// One occurrence of a recurring event changed or skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct EventException {
    /// The occurrence's id, the snowflake of the start it would have had.
    pub id: String,
    pub canceled: bool,
    /// When it starts and ends instead, in Unix seconds.
    pub start: Option<i64>,
    pub end: Option<i64>,
}

impl ServerEvent {
    /// Whether this account is interested in what the event shows: the
    /// occurrence of a recurring one, or the event.
    pub fn interested_here(&self) -> bool {
        self.occurrence.unwrap_or(self.mine)
    }

    /// The id Discord gives the occurrence a recurring event shows: the
    /// snowflake of its start, as its answers for one occurrence use.
    pub fn occurrence_id(&self) -> String {
        occurrence_id(self.start)
    }
}

/// The id Discord gives the occurrence of a recurring event that starts
/// (or would start) at `start`, Unix seconds: the snowflake of that time.
pub fn occurrence_id(start: i64) -> String {
    /// Discord's epoch, the first second of 2015, in Unix seconds.
    const DISCORD_EPOCH: i64 = 1_420_070_400;
    let ms = u64::try_from(start.saturating_sub(DISCORD_EPOCH)).unwrap_or_default() * 1000;
    (ms << 22).to_string()
}

/// How an event repeats, as Discord's Event Frequency offers it: never,
/// weekly or every other week on its weekday, monthly on its weekday's
/// place in the month, yearly on its date, every day, every weekday, or
/// every weekend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EventRepeat {
    #[default]
    Never,
    Weekly,
    EveryOtherWeek,
    Monthly,
    Yearly,
    Daily,
    Weekdays,
    Weekends,
}

impl EventRepeat {
    /// Each, in the order Discord's Event Frequency lists them.
    pub const ALL: [Self; 8] = [
        Self::Never,
        Self::Weekly,
        Self::EveryOtherWeek,
        Self::Monthly,
        Self::Yearly,
        Self::Daily,
        Self::Weekdays,
        Self::Weekends,
    ];
}

#[cfg(feature = "discord")]
impl From<backcord_discord::scheduled_event::Repeat> for EventRepeat {
    fn from(repeat: backcord_discord::scheduled_event::Repeat) -> Self {
        use backcord_discord::scheduled_event::Repeat;
        match repeat {
            Repeat::Never => Self::Never,
            Repeat::Weekly => Self::Weekly,
            Repeat::EveryOtherWeek => Self::EveryOtherWeek,
            Repeat::Monthly => Self::Monthly,
            Repeat::Yearly => Self::Yearly,
            Repeat::Daily => Self::Daily,
            Repeat::Weekdays => Self::Weekdays,
            Repeat::Weekends => Self::Weekends,
        }
    }
}

#[cfg(feature = "discord")]
impl From<EventRepeat> for backcord_discord::scheduled_event::Repeat {
    fn from(repeat: EventRepeat) -> Self {
        match repeat {
            EventRepeat::Never => Self::Never,
            EventRepeat::Weekly => Self::Weekly,
            EventRepeat::EveryOtherWeek => Self::EveryOtherWeek,
            EventRepeat::Monthly => Self::Monthly,
            EventRepeat::Yearly => Self::Yearly,
            EventRepeat::Daily => Self::Daily,
            EventRepeat::Weekdays => Self::Weekdays,
            EventRepeat::Weekends => Self::Weekends,
        }
    }
}

/// What a Discord server's scheduled event shows from its link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPreview {
    /// The event and its server, by their Discord ids.
    pub event: String,
    pub guild: String,
    pub name: String,
    /// What the event says about itself, when it says anything.
    pub description: Option<String>,
    /// When it starts and ends, in Unix seconds.
    pub starts_at: u64,
    pub ends_at: Option<u64>,
    /// The channel it happens in, by its room id, or where it happens
    /// when it happens somewhere else.
    pub room: Option<String>,
    pub location: Option<String>,
    /// Who made the event, when Discord says, and how many people are
    /// interested, when it counts them.
    pub creator: Option<String>,
    pub interested_count: Option<u64>,
    /// The event is going on now, or has ended or was canceled.
    pub active: bool,
    pub over: bool,
    /// This account is interested in the event.
    pub interested: bool,
}

impl EventPreview {
    /// Marks this account interested or not, and counts it.
    pub fn set_interested(&mut self, interested: bool) {
        if self.interested == interested {
            return;
        }
        self.interested = interested;
        if let Some(count) = self.interested_count.as_mut() {
            *count = if interested {
                count.saturating_add(1)
            } else {
                count.saturating_sub(1)
            };
        }
    }
}

/// What a server's Events dialog asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsCommand {
    /// The server's scheduled and active events, with their counts and
    /// this account's interest, into the server's [`ServerEvent`]s.
    /// [`EventsAnswer::Loaded`] follows.
    Load { guild: String },
    /// Who is interested in an event. [`EventsAnswer::Users`] follows.
    Users { guild: String, event: String },
    /// Make an event, or change the one `event` names.
    /// [`EventsAnswer::Changed`] follows, as for the rest.
    Save {
        guild: String,
        event: Option<String>,
        draft: Box<EventDraft>,
        /// The number its answer gives back, as for the rest.
        ask: u64,
    },
    /// Start (2), end (3) or cancel (4) an event.
    Status {
        guild: String,
        event: String,
        status: u8,
        ask: u64,
    },
    Delete {
        guild: String,
        event: String,
        ask: u64,
    },
    /// Answer for a recurring event, step by step: for its series or the
    /// occurrence it shows. [`EventsAnswer::Rsvp`] follows.
    Rsvp {
        guild: String,
        event: String,
        steps: Vec<RsvpStep>,
    },
    /// Change or skip the occurrence of a recurring event that would start
    /// at `original` (Unix seconds), or put it back as the series has it
    /// (none). [`EventsAnswer::Changed`] follows.
    Occurrence {
        guild: String,
        event: String,
        original: i64,
        change: Option<OccurrenceChange>,
        ask: u64,
    },
}

/// What becomes of one occurrence: skipped, or moved to `start` and `end`
/// (Unix seconds).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OccurrenceChange {
    pub canceled: bool,
    pub start: Option<i64>,
    pub end: Option<i64>,
}

/// One answer an RSVP picker sends, as Discord's client sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RsvpStep {
    /// Interested in the whole series, or no longer.
    Series(bool),
    /// For one occurrence, by its id: interested in it, not interested in
    /// it, or no answer of its own (none).
    Occurrence { id: String, answer: Option<bool> },
}

/// What the event form makes or changes an event into.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventDraft {
    /// 1 a stage channel, 2 a voice channel, 3 somewhere else.
    pub kind: u8,
    /// The channel, by its Discord id, or where it is.
    pub channel: Option<String>,
    pub location: Option<String>,
    pub name: String,
    pub description: String,
    /// When it starts and ends, in Unix seconds.
    pub start: i64,
    pub end: Option<i64>,
    /// A picture file to make its cover; none keeps the one it has.
    pub cover: Option<String>,
    /// How it repeats, from its start's day on this computer's calendar.
    pub repeat: EventRepeat,
    /// An edit leaves the repeat rule Discord has as it is.
    pub keep_repeat: bool,
}

/// What Discord answered an [`EventsCommand`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventsAnswer {
    Loaded {
        guild: String,
        result: Result<(), String>,
    },
    Users {
        event: String,
        result: Result<Vec<EventPerson>, String>,
    },
    /// An event made, changed or deleted, by the id it had; none for one
    /// made. `ask` is the command's number.
    Changed {
        guild: String,
        event: Option<String>,
        ask: u64,
        result: Result<(), String>,
    },
    /// The RSVP picker's answer went, or why it didn't.
    Rsvp {
        event: String,
        result: Result<(), String>,
    },
}

/// Someone interested in an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPerson {
    pub id: String,
    pub name: String,
    pub avatar: String,
}
