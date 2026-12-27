//! Every server's scheduled events in one list, for the All Events page:
//! those under way first, then the rest as they come, each at the date its
//! own dialog shows. They are the servers' own ([`ServerEvent`]s, kept by
//! the gateway), so nothing is asked of Discord for it.

use std::sync::Arc;

use super::event_calendar::occurrences;
use crate::{
    chat::{ChatServer, EventRepeat, ServerEvent},
    name_search::{fold, holds},
};

/// Which events the page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EventsShown {
    #[default]
    All,
    /// Those this account is interested in.
    Interested,
    /// Those under way now.
    UnderWay,
}

/// An event in the list, with its server.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ListedEvent<'a> {
    pub server: &'a ChatServer,
    pub event: &'a ServerEvent,
    /// When it starts and ends, in Unix seconds: a series' next date, where
    /// an exception moved it.
    pub start: i64,
    pub end: Option<i64>,
    /// That date of a series is skipped.
    pub canceled: bool,
}

/// The servers' events `shown` asks for whose name, place or server has
/// `query` in it: those under way first, then the soonest.
pub fn all_events<'a>(
    servers: &'a [Arc<ChatServer>],
    shown: EventsShown,
    query: &str,
) -> Vec<ListedEvent<'a>> {
    let query = fold(query.trim());
    let named = |name: &str| holds(&fold(name), &query);
    let mut listed: Vec<ListedEvent<'a>> = Vec::new();
    for server in servers.iter().map(Arc::as_ref) {
        if server.events.is_empty() {
            continue;
        }
        let whole = query.is_empty() || named(&server.name);
        listed.extend(
            server
                .events
                .iter()
                .filter(|event| match shown {
                    EventsShown::All => true,
                    EventsShown::Interested => event.interested_here(),
                    EventsShown::UnderWay => event.active,
                })
                .filter(|event| {
                    whole || named(&event.name) || event.location.as_deref().is_some_and(named)
                })
                .map(|event| listed_event(server, event)),
        );
    }
    listed.sort_by(|a, b| {
        (!a.event.active, a.start, &a.event.name).cmp(&(!b.event.active, b.start, &b.event.name))
    });
    listed
}

fn listed_event<'a>(server: &'a ChatServer, event: &'a ServerEvent) -> ListedEvent<'a> {
    let next = (event.repeat != EventRepeat::Never)
        .then(|| occurrences(event, 1).into_iter().next())
        .flatten();
    let (start, end, canceled) = match next {
        Some(next) => (next.start, next.end, next.canceled),
        None => (event.start, event.end, false),
    };
    ListedEvent {
        server,
        event,
        start,
        end,
        canceled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{EventException, occurrence_id};

    /// The first of January 2030, 10:00 UTC.
    const START: i64 = 1_893_492_000;

    fn event(id: &str, name: &str, start: i64) -> ServerEvent {
        ServerEvent {
            id: id.into(),
            name: name.into(),
            start,
            ..ServerEvent::default()
        }
    }

    fn server(id: &str, name: &str, events: Vec<ServerEvent>) -> Arc<ChatServer> {
        Arc::new(ChatServer {
            id: id.into(),
            name: name.into(),
            events,
            ..ChatServer::default()
        })
    }

    #[test]
    fn every_servers_events_are_one_list_soonest_first() {
        let servers = [
            server(
                "discord:1",
                "Chess Club",
                vec![
                    event("10", "Finals", START + 7200),
                    ServerEvent {
                        active: true,
                        ..event("11", "Blitz", START + 9000)
                    },
                ],
            ),
            server("discord:2", "Empty", vec![]),
            server(
                "discord:3",
                "Hikers",
                vec![ServerEvent {
                    mine: true,
                    location: Some("Caffè Centrale".into()),
                    ..event("30", "Walk", START)
                }],
            ),
        ];
        let ids = |shown, query| -> Vec<&str> {
            all_events(&servers, shown, query)
                .into_iter()
                .map(|listed| listed.event.id.as_str())
                .collect()
        };
        assert_eq!(ids(EventsShown::All, ""), ["11", "30", "10"]);
        assert_eq!(ids(EventsShown::Interested, ""), ["30"]);
        assert_eq!(ids(EventsShown::UnderWay, ""), ["11"]);
        // By the event's name, its server's, and where it is.
        assert_eq!(ids(EventsShown::All, "FINAL"), ["10"]);
        assert_eq!(ids(EventsShown::All, " chess "), ["11", "10"]);
        assert_eq!(ids(EventsShown::All, "caffe"), ["30"]);
        assert!(ids(EventsShown::Interested, "chess").is_empty());
    }

    #[test]
    fn a_series_is_listed_at_the_date_it_moved_to() {
        let series = ServerEvent {
            repeat: EventRepeat::Weekly,
            end: Some(START + 3600),
            exceptions: vec![EventException {
                id: occurrence_id(START),
                start: Some(START + 7200),
                ..EventException::default()
            }],
            ..event("1", "Quiz", START)
        };
        let servers = [server("discord:1", "Club", vec![series])];
        let listed = all_events(&servers, EventsShown::All, "");
        assert_eq!(listed[0].start, START + 7200);
        assert_eq!(listed[0].end, Some(START + 10_800));
        assert!(!listed[0].canceled);
    }
}
