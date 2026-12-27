//! A server's scheduled events: what one shows from its link, and being
//! interested in it. Discord's client resolves an event with
//! `GET /guilds/{guild}/scheduled-events/{event}`, reads this account's
//! subscriptions with `GET /users/@me/scheduled-events`, and subscribes
//! or unsubscribes with `PUT` or `DELETE` on
//! `/guilds/{guild}/scheduled-events/{event}/users/@me`, or, for one
//! occurrence of a recurring event, on
//! `/guilds/{guild}/scheduled-events/{event}/{occurrence}/users/@me`; see
//! https://docs.discord.food/resources/guild-scheduled-event.

use serde_json::Value;

/// An event that hasn't started yet, and one going on now.
const SCHEDULED: u64 = 1;
const ACTIVE: u64 = 2;
/// The response of a subscription the Interested button makes, and of an
/// occurrence marked Not Interested.
pub const INTERESTED: u64 = 1;
pub const UNINTERESTED: u64 = 0;
/// Discord's epoch, the first second of 2015, in Unix milliseconds.
const DISCORD_EPOCH: u64 = 1_420_070_400_000;

/// The id of the occurrence of a recurring event that starts at `start`
/// (as Discord writes times): the snowflake of that time, which Discord's
/// exceptions and the answers for one occurrence use.
pub fn occurrence_id(start: &str) -> Option<String> {
    let ms = crate::message::iso_ms(start)?;
    Some((ms.checked_sub(DISCORD_EPOCH)? << 22).to_string())
}

/// This account's own answer for one occurrence of the event `id`, by
/// the occurrence's id, among its subscriptions: interested in it or not.
pub fn occurrence_answer(subscriptions: &Value, id: &str, occurrence: &str) -> Option<bool> {
    subscriptions
        .as_array()?
        .iter()
        .find(|subscription| {
            subscription["guild_scheduled_event_id"].as_str() == Some(id)
                && subscription["guild_scheduled_event_exception_id"].as_str() == Some(occurrence)
        })
        .map(|subscription| subscription["response"].as_u64() != Some(UNINTERESTED))
}

/// What a scheduled event shows from its link, from
/// `GET /guilds/{guild}/scheduled-events/{event}` with its user count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub id: String,
    pub guild: String,
    pub name: String,
    /// What the event says about itself, when it says anything.
    pub description: Option<String>,
    /// When it starts and ends, as Discord timestamps them; an event
    /// somewhere else always says when it ends.
    pub starts_at: String,
    pub ends_at: Option<String>,
    /// The voice or stage channel it happens in, when it happens in one.
    pub channel: Option<String>,
    /// Where it happens, when it happens somewhere else.
    pub location: Option<String>,
    /// Who made the event, by the name Discord shows for them, when it
    /// says.
    pub creator: Option<String>,
    /// How many people are interested, when Discord counts them.
    pub interested_count: Option<u64>,
    /// The event is going on now.
    pub active: bool,
    /// The event has ended or was canceled, so interest can't change.
    pub over: bool,
    /// This account is interested in the event.
    pub interested: bool,
}

impl Preview {
    /// The preview of a scheduled event object, with whether this
    /// account is interested in it.
    pub fn of(event: &Value, interested: bool) -> Option<Self> {
        let status = event["status"].as_u64().unwrap_or_default();
        let creator = &event["creator"];
        Some(Self {
            id: event["id"].as_str()?.to_owned(),
            guild: event["guild_id"].as_str()?.to_owned(),
            name: event["name"].as_str().unwrap_or_default().to_owned(),
            description: event["description"].as_str().map(str::to_owned),
            starts_at: event["scheduled_start_time"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            ends_at: event["scheduled_end_time"].as_str().map(str::to_owned),
            channel: event["channel_id"].as_str().map(str::to_owned),
            location: event["entity_metadata"]["location"]
                .as_str()
                .map(str::to_owned),
            creator: creator["global_name"]
                .as_str()
                .or_else(|| creator["username"].as_str())
                .map(str::to_owned),
            interested_count: event["user_count"].as_u64(),
            active: status == ACTIVE,
            over: !matches!(status, SCHEDULED | ACTIVE),
            interested,
        })
    }
}

/// Whether the event `id` is among this account's subscriptions, from
/// `GET /users/@me/scheduled-events`: subscribed with an interested
/// response, as Discord's Interested button leaves it. A subscription to
/// one occurrence of a recurring event, with its exception id, is an
/// answer of its own and doesn't count for the series.
pub fn interested_in(subscriptions: &Value, id: &str) -> bool {
    subscriptions.as_array().is_some_and(|subscriptions| {
        subscriptions.iter().any(|subscription| {
            subscription["guild_scheduled_event_id"].as_str() == Some(id)
                && subscription["guild_scheduled_event_exception_id"].is_null()
                && subscription["response"].as_u64() == Some(INTERESTED)
        })
    })
}

/// A server's events from `GET /guilds/{guild}/scheduled-events`, with
/// whether this account is interested in each from its subscriptions, and
/// in the occurrence a recurring one shows.
pub fn listed(list: &Value, subscriptions: &Value) -> Vec<crate::ready::ScheduledEvent> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(crate::ready::ScheduledEvent::parse)
        .map(|mut event| {
            event.mine = interested_in(subscriptions, &event.id);
            if event.repeat != Repeat::Never {
                event.occurrence = occurrence_id(&event.start).and_then(|occurrence| {
                    occurrence_answer(subscriptions, &event.id, &occurrence)
                });
            }
            event
        })
        .collect()
}

/// One occurrence of a recurring event changed or skipped, as Discord's
/// `guild_scheduled_event_exceptions` and its
/// GUILD_SCHEDULED_EVENT_EXCEPTION_* dispatches give it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Exception {
    /// The occurrence's id, the snowflake of the start it would have had
    /// ([`occurrence_id`]).
    pub id: String,
    /// Skipped: "Cancel this Event".
    pub canceled: bool,
    /// When it starts and ends instead, as Discord's ISO 8601 times.
    pub start: Option<String>,
    pub end: Option<String>,
}

impl Exception {
    /// An exception object, with the event it's of.
    pub fn parse(value: &Value) -> Option<(String, Self)> {
        Some((
            value["event_id"].as_str()?.to_owned(),
            Self {
                id: value["event_exception_id"].as_str()?.to_owned(),
                canceled: value["is_canceled"].as_bool().unwrap_or(false),
                start: value["scheduled_start_time"].as_str().map(str::to_owned),
                end: value["scheduled_end_time"].as_str().map(str::to_owned),
            },
        ))
    }
}

/// An event's exceptions, from its `guild_scheduled_event_exceptions`.
pub fn exceptions(list: &Value) -> Vec<Exception> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Exception::parse)
        .map(|(_, exception)| exception)
        .collect()
}

/// The body of `POST /guilds/{guild}/scheduled-events/{event}/exceptions`,
/// which changes or skips the occurrence that would start at `original`
/// (ISO 8601), replacing what was said of it before; see
/// https://docs.discord.food/resources/guild-scheduled-event.
pub fn exception_body(
    original: &str,
    canceled: bool,
    start: Option<&str>,
    end: Option<&str>,
) -> Value {
    serde_json::json!({
        "original_scheduled_start_time": original,
        "is_canceled": canceled,
        "scheduled_start_time": start,
        "scheduled_end_time": end,
    })
}

/// Someone interested in an event, as Who's interested lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventUser {
    pub id: String,
    /// Their name in the server, else their display name or username.
    pub name: String,
    pub avatar: String,
}

/// Those `GET /guilds/{guild}/scheduled-events/{event}/users` lists, which
/// Discord gives as a `users` list of users with their `guild_member`,
/// or as a list of event users with their `user` and `member`.
pub fn users(answer: &Value) -> Vec<EventUser> {
    let rows: Vec<(&Value, &Value)> = match answer["users"].as_array() {
        Some(users) => users
            .iter()
            .map(|user| (user, &user["guild_member"]))
            .collect(),
        None => answer
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| (&row["user"], &row["member"]))
            .collect(),
    };
    rows.into_iter()
        .filter_map(|(user, member)| {
            let id = user["id"].as_str()?;
            let name = crate::ready::member_name(member, user).unwrap_or("Discord user");
            Some(EventUser {
                id: id.to_owned(),
                name: name.to_owned(),
                avatar: crate::ready::avatar(id, user["avatar"].as_str()),
            })
        })
        .collect()
}

/// How an event repeats, as Discord's Event Frequency offers it: never,
/// weekly or every other week on its weekday, monthly on its weekday's
/// place in the month (the second Tuesday), yearly on its date, every day,
/// every weekday, or every weekend; a `recurrence_rule` Discord's client
/// doesn't offer reads as never.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Repeat {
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

/// Discord's `frequency`s.
const YEARLY: u64 = 0;
const MONTHLY: u64 = 1;
const WEEKLY: u64 = 2;
const DAILY: u64 = 3;
/// Discord's weekdays, 0 Monday to 6 Sunday.
const WEEKDAYS: [u8; 5] = [0, 1, 2, 3, 4];
const WEEKENDS: [u8; 2] = [5, 6];

/// A set of weekdays `shift` days on, in the order Discord takes them.
fn shifted(set: &[u8], shift: i8) -> impl Iterator<Item = u8> + '_ {
    set.iter()
        .map(move |&day| (day + 7).wrapping_add_signed(shift) % 7)
}

impl Repeat {
    /// How an event's `recurrence_rule` repeats, and for one on weekdays or
    /// weekends, how many days its rule's calendar (UTC) is ahead of the
    /// one it was made on: -1, 0 or 1.
    pub fn parse(rule: &Value) -> (Self, i8) {
        let days: Vec<u64> = rule["by_weekday"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .collect();
        let shift = |set: &[u8]| {
            [0, -1, 1]
                .into_iter()
                .find(|&shift| days.iter().copied().eq(shifted(set, shift).map(u64::from)))
        };
        if rule["frequency"].as_u64() == Some(DAILY) {
            return if let Some(shift) = shift(&WEEKDAYS) {
                (Self::Weekdays, shift)
            } else if let Some(shift) = shift(&WEEKENDS) {
                (Self::Weekends, shift)
            } else {
                (Self::Daily, 0)
            };
        }
        let repeat = match (
            rule["frequency"].as_u64(),
            rule["interval"].as_u64().unwrap_or(1),
        ) {
            (Some(WEEKLY), 2) => Self::EveryOtherWeek,
            (Some(WEEKLY), _) => Self::Weekly,
            (Some(MONTHLY), _) => Self::Monthly,
            (Some(YEARLY), _) => Self::Yearly,
            _ => Self::Never,
        };
        (repeat, 0)
    }

    /// The `recurrence_rule` of an event starting at `start` (Discord's
    /// ISO 8601 time) on `day`, as the person's calendar has it; null for
    /// one that doesn't repeat. Its days are UTC's, as its start is: near
    /// midnight that is the day before or after the person's.
    pub fn rule(self, start: &str, day: chrono::NaiveDate) -> Value {
        use chrono::Datelike;
        let own = day;
        let day = chrono::DateTime::parse_from_rfc3339(start)
            .map_or(own, |start| start.naive_utc().date());
        let shift = i8::try_from((day - own).num_days().clamp(-1, 1)).unwrap_or(0);
        let weekday = day.weekday().num_days_from_monday();
        let (frequency, interval) = match self {
            Self::Never => return Value::Null,
            Self::Weekly => (WEEKLY, 1),
            Self::EveryOtherWeek => (WEEKLY, 2),
            Self::Monthly => (MONTHLY, 1),
            Self::Yearly => (YEARLY, 1),
            Self::Daily | Self::Weekdays | Self::Weekends => (DAILY, 1),
        };
        let by_weekday = match self {
            Self::Weekly | Self::EveryOtherWeek => serde_json::json!([weekday]),
            Self::Weekdays => serde_json::json!(shifted(&WEEKDAYS, shift).collect::<Vec<_>>()),
            Self::Weekends => serde_json::json!(shifted(&WEEKENDS, shift).collect::<Vec<_>>()),
            _ => Value::Null,
        };
        let yearly = self == Self::Yearly;
        serde_json::json!({
            "start": start,
            "end": null,
            "frequency": frequency,
            "interval": interval,
            "by_weekday": by_weekday,
            "by_n_weekday": (self == Self::Monthly)
                .then(|| serde_json::json!([{"n": (day.day() - 1) / 7 + 1, "day": weekday}])),
            "by_month": yearly.then(|| [day.month()]),
            "by_month_day": yearly.then(|| [day.day()]),
            "by_year_day": null,
            "count": null,
        })
    }
}

/// What the event form sends: where (`kind`, one of
/// [`crate::ready::EVENT_STAGE`], `EVENT_VOICE` or `EVENT_EXTERNAL`,
/// with its channel or location), what, and when, as ISO 8601 times.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventForm {
    pub kind: u8,
    pub channel: Option<String>,
    pub location: Option<String>,
    pub name: String,
    pub description: String,
    pub start: String,
    pub end: Option<String>,
    /// A new cover as a data URI; none keeps the one it has.
    pub image: Option<String>,
    /// How it repeats, from its start's day on the person's calendar;
    /// without the day the rule isn't sent, and an edit keeps the event's.
    pub repeat: Repeat,
    pub day: Option<chrono::NaiveDate>,
}

impl EventForm {
    /// The body of `POST /guilds/{guild}/scheduled-events`, or of the
    /// `PATCH` that edits one, as Discord's client sends it: a server-only
    /// event (`privacy_level` 2); an event elsewhere with no channel, its
    /// location and an end, one in a channel with no metadata.
    pub fn body(&self) -> Value {
        let external = self.kind == crate::ready::EVENT_EXTERNAL;
        let mut body = serde_json::json!({
            "name": self.name.trim(),
            "privacy_level": 2,
            "scheduled_start_time": self.start,
            "scheduled_end_time": self.end,
            "description": (!self.description.trim().is_empty()).then(|| self.description.trim()),
            "entity_type": self.kind,
            "channel_id": if external { None } else { self.channel.as_deref() },
            "entity_metadata": if external {
                serde_json::json!({"location": self.location.as_deref().unwrap_or_default().trim()})
            } else {
                Value::Null
            },
        });
        if let Some(image) = &self.image {
            body["image"] = Value::String(image.clone());
        }
        if let Some(day) = self.day {
            body["recurrence_rule"] = self.repeat.rule(&self.start, day);
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn lists_events_with_this_accounts_interest() {
        let list = json!([
            {"id": "1", "name": "A", "scheduled_start_time": "2030-01-02T00:00:00+00:00", "status": 1, "user_count": 3},
            {"id": "2", "name": "B", "scheduled_start_time": "2030-01-01T00:00:00+00:00", "status": 2},
        ]);
        let own = json!([{"guild_scheduled_event_id": "2", "user_id": "9", "response": 1}]);
        let events = listed(&list, &own);
        assert_eq!(events.len(), 2);
        assert!(!events[0].mine && events[1].mine);
        assert_eq!(events[0].interested, 3);
    }

    #[test]
    fn an_occurrence_is_its_starts_snowflake_with_its_own_answer() {
        // 2015-01-01T00:00:01Z is a second after Discord's epoch.
        assert_eq!(
            occurrence_id("2015-01-01T00:00:01+00:00").as_deref(),
            Some((1000u64 << 22).to_string().as_str())
        );
        assert_eq!(occurrence_id("2014-12-31T00:00:00+00:00"), None);
        let start = "2030-01-01T10:00:00+00:00";
        let occurrence = occurrence_id(start).unwrap();
        let rule = json!({"frequency": 2, "interval": 1, "by_weekday": [1]});
        let list = json!([
            {"id": "1", "name": "A", "scheduled_start_time": start, "status": 1, "recurrence_rule": rule},
            {"id": "2", "name": "B", "scheduled_start_time": start, "status": 1, "recurrence_rule": rule},
        ]);
        let own = json!([
            {"guild_scheduled_event_id": "1", "user_id": "9", "response": 1},
            {"guild_scheduled_event_id": "1", "guild_scheduled_event_exception_id": occurrence, "user_id": "9", "response": 0},
            {"guild_scheduled_event_id": "2", "guild_scheduled_event_exception_id": occurrence, "user_id": "9", "response": 1},
        ]);
        let events = listed(&list, &own);
        assert_eq!((events[0].mine, events[0].occurrence), (true, Some(false)));
        assert_eq!((events[1].mine, events[1].occurrence), (false, Some(true)));
    }

    #[test]
    fn reads_an_events_exceptions_and_what_changing_one_sends() {
        let list = json!([
            {"event_id": "1", "event_exception_id": "77", "is_canceled": true,
             "scheduled_start_time": null, "scheduled_end_time": null},
            {"event_id": "1", "event_exception_id": "78", "is_canceled": false,
             "scheduled_start_time": "2030-01-08T11:00:00+00:00", "scheduled_end_time": null},
            {"event_id": "1"},
        ]);
        let read = exceptions(&list);
        assert_eq!(read.len(), 2);
        assert!(read[0].canceled && read[0].start.is_none());
        assert_eq!(read[1].start.as_deref(), Some("2030-01-08T11:00:00+00:00"));
        let body = exception_body("2030-01-08T10:00:00Z", true, None, None);
        assert_eq!(
            body["original_scheduled_start_time"],
            "2030-01-08T10:00:00Z"
        );
        assert_eq!(
            (&body["is_canceled"], &body["scheduled_start_time"]),
            (&json!(true), &Value::Null)
        );
    }

    #[test]
    fn reads_whos_interested_either_way_discord_lists_them() {
        let wrapped = json!({"users": [
            {"id": "5", "username": "ann", "global_name": "Ann", "avatar": null, "guild_member": {"nick": "Annie"}},
            {"id": "6", "username": "bob"},
            {"id": "8", "username": "dee", "guild_member": {"nick": "\u{3164}"}},
        ]});
        let names: Vec<_> = users(&wrapped).into_iter().map(|user| user.name).collect();
        assert_eq!(names, ["Annie", "bob", "dee"], "a blank nickname gives way");
        let rows = json!([{"guild_scheduled_event_id": "1", "user": {"id": "7", "username": "cy"}, "member": null}]);
        assert_eq!(users(&rows)[0].name, "cy");
    }

    #[test]
    fn an_event_form_sends_what_its_place_needs() {
        let mut form = EventForm {
            kind: crate::ready::EVENT_EXTERNAL,
            channel: Some("5".into()),
            location: Some(" Park ".into()),
            name: " Picnic ".into(),
            description: String::new(),
            start: "2030-01-01T10:00:00Z".into(),
            end: Some("2030-01-01T12:00:00Z".into()),
            image: None,
            ..EventForm::default()
        };
        let body = form.body();
        assert_eq!(body["name"], "Picnic");
        assert_eq!(body["channel_id"], Value::Null);
        assert_eq!(body["entity_metadata"]["location"], "Park");
        assert_eq!(body["description"], Value::Null);
        assert!(body.get("image").is_none());
        form.kind = crate::ready::EVENT_VOICE;
        form.end = None;
        form.image = Some("data:image/png;base64,AA==".into());
        let body = form.body();
        assert_eq!(
            (body["channel_id"].as_str(), body["entity_type"].as_u64()),
            (Some("5"), Some(2))
        );
        assert_eq!(body["entity_metadata"], Value::Null);
        assert_eq!(body["image"], "data:image/png;base64,AA==");
    }

    /// Discord keeps an event's start and its rule's days in UTC: with the
    /// person's own weekday, one at half past midnight in Rome would come
    /// back a day late.
    #[test]
    fn a_repeat_near_midnight_is_on_utcs_day() {
        // Tuesday the 10th at 00:30 in Rome, and Monday the 9th at 20:00 in
        // New York.
        let date = |day| chrono::NaiveDate::from_ymd_opt(2030, 12, day).unwrap();
        let (rome, york) = ("2030-12-09T23:30:00Z", "2030-12-10T01:00:00Z");
        let days = |repeat: Repeat, start, day| repeat.rule(start, day)["by_weekday"].clone();
        assert_eq!(days(Repeat::Weekly, rome, date(10)), json!([0]));
        assert_eq!(days(Repeat::EveryOtherWeek, york, date(9)), json!([1]));
        assert_eq!(
            Repeat::Monthly.rule(rome, date(10))["by_n_weekday"],
            json!([{"n": 2, "day": 0}])
        );
        assert_eq!(
            Repeat::Yearly.rule(rome, date(10))["by_month_day"],
            json!([9])
        );
        // The sets Discord takes, and what each reads back as.
        for (repeat, start, day, set, shift) in [
            (Repeat::Weekdays, rome, 10, json!([6, 0, 1, 2, 3]), -1),
            (Repeat::Weekends, rome, 10, json!([4, 5]), -1),
            (Repeat::Weekdays, york, 9, json!([1, 2, 3, 4, 5]), 1),
            (Repeat::Weekends, york, 9, json!([6, 0]), 1),
        ] {
            let rule = repeat.rule(start, date(day));
            assert_eq!(rule["by_weekday"], set);
            assert_eq!(Repeat::parse(&rule), (repeat, shift));
        }
    }

    #[test]
    fn a_repeat_becomes_discords_rule_and_back() {
        // Tuesday the 10th of December 2030, the second in its month.
        let day = chrono::NaiveDate::from_ymd_opt(2030, 12, 10).unwrap();
        let start = "2030-12-10T18:00:00Z";
        assert_eq!(Repeat::Never.rule(start, day), Value::Null);
        let weekly = Repeat::EveryOtherWeek.rule(start, day);
        assert_eq!(
            (
                &weekly["frequency"],
                &weekly["interval"],
                &weekly["by_weekday"]
            ),
            (&json!(2), &json!(2), &json!([1]))
        );
        let monthly = Repeat::Monthly.rule(start, day);
        assert_eq!(monthly["by_n_weekday"], json!([{"n": 2, "day": 1}]));
        let yearly = Repeat::Yearly.rule(start, day);
        assert_eq!(
            (&yearly["by_month"], &yearly["by_month_day"]),
            (&json!([12]), &json!([10]))
        );
        for repeat in [
            Repeat::Never,
            Repeat::Weekly,
            Repeat::EveryOtherWeek,
            Repeat::Monthly,
            Repeat::Yearly,
            Repeat::Daily,
            Repeat::Weekdays,
            Repeat::Weekends,
        ] {
            assert_eq!(Repeat::parse(&repeat.rule(start, day)), (repeat, 0));
        }
    }

    fn event(status: u64) -> Value {
        json!({
            "id": "1059954443799498922",
            "guild_id": "1046920999469330512",
            "name": "Alien meetup",
            "description": "Aliens only!",
            "channel_id": null,
            "creator": {"id": "10", "username": "dziurwa", "global_name": "Dziurwa"},
            "scheduled_start_time": "2023-12-31T23:00:00+00:00",
            "scheduled_end_time": "2024-01-01T23:00:00+00:00",
            "status": status,
            "entity_type": 3,
            "entity_metadata": {"location": "somewhere in ocean"},
            "user_count": 7,
        })
    }

    #[test]
    fn reads_what_an_event_shows_from_its_link() {
        let preview = Preview::of(&event(1), true).unwrap();
        assert_eq!(preview.name, "Alien meetup");
        assert_eq!(preview.location.as_deref(), Some("somewhere in ocean"));
        assert_eq!(preview.creator.as_deref(), Some("Dziurwa"));
        assert_eq!(preview.interested_count, Some(7));
        assert!(preview.interested && !preview.active && !preview.over);
    }

    #[test]
    fn an_ended_or_canceled_event_is_over() {
        assert!(Preview::of(&event(3), false).unwrap().over);
        assert!(Preview::of(&event(4), false).unwrap().over);
        let live = Preview::of(&event(2), false).unwrap();
        assert!(live.active && !live.over);
    }

    #[test]
    fn interest_reads_from_the_accounts_subscriptions() {
        let subscriptions = json!([
            {"guild_scheduled_event_id": "11", "user_id": "99", "response": 1},
            {"guild_scheduled_event_id": "12", "user_id": "99", "response": 0},
            // Interested in one occurrence of a recurring event only.
            {"guild_scheduled_event_id": "14", "guild_scheduled_event_exception_id": "15",
             "user_id": "99", "response": 1},
        ]);
        assert!(interested_in(&subscriptions, "11"));
        assert!(!interested_in(&subscriptions, "12"));
        assert!(!interested_in(&subscriptions, "14"));
        assert!(!interested_in(&subscriptions, "13"));
        assert!(!interested_in(&json!([]), "11"));
    }
}
