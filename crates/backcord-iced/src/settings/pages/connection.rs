//! Advanced's Connection: how the connection to Discord goes, and how it
//! went when it last dropped, in words that can be copied to ask for help:
//! nothing in them names the account, its login or its network.

use backcord_core::backcord_discord::gateway_stats::{self, Drop, Health};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use crate::{
    app::Message,
    bot_tools::span,
    controls::{Kind, action},
    form,
    settings::{Event, Page},
};

impl<'a> Page<'a> {
    pub(super) fn discord_connection(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (connected, ping) = gateway_stats::now();
        let words = words(
            &gateway_stats::health(),
            connected.filter(|_| self.cx.state.discord_online),
            ping,
        );
        let copy = action(
            theme,
            tr("Copy"),
            Kind::Plain,
            Some(Message::Settings(Event::CopyConnection(words.clone()))),
        )
        .small();
        form::group([
            form::heading(theme, tr("CONNECTION")),
            form::note(
                theme,
                tr(
                    "How the connection to Discord goes, to tell a problem of your network from one of BACKCORD's. The copy has no login, name or address in it.",
                ),
            ),
            form::beside(text(words).size(14).color(theme.text), copy),
        ])
    }
}

/// A line each: the state, the ping, the last drop and why, the last time
/// the session went on, the new ones of the hour.
fn words(
    health: &Health,
    connected: Option<std::time::Duration>,
    ping: Option<std::time::Duration>,
) -> String {
    let ago = |at| t(format!("{} ago", span(at)));
    let mut lines = vec![match (connected, health.next) {
        (Some(since), _) => format!("{}: {}", tr("Connected for"), span(since)),
        (None, Some(wait)) => format!("{}: {}", tr("Not connected, next try in"), span(wait)),
        (None, None) => tr("Not connected, connecting now").to_owned(),
    }];
    if let Some(ping) = ping.filter(|_| connected.is_some()) {
        lines.push(format!("{}: {} ms", tr("Ping"), ping.as_millis()));
    }
    if let Some((at, why)) = health.dropped {
        let why = match why {
            Drop::Closed(code) => t(format!("Discord closed it, code {code}")),
            Drop::Ended => tr("Discord ended the session").to_owned(),
            Drop::Limit => tr("too many new sessions within the hour").to_owned(),
            Drop::Broken => tr("the connection broke or didn't open").to_owned(),
        };
        lines.push(format!("{}: {} ({why})", tr("Last drop"), ago(at)));
    }
    if let Some(at) = health.resumed {
        lines.push(format!("{}: {}", tr("Last resumed"), ago(at)));
    }
    if let Some(at) = health.began {
        lines.push(format!("{}: {}", tr("Last new session"), ago(at)));
    }
    lines.push(format!(
        "{}: {}/{}",
        tr("New sessions this hour"),
        health.sessions,
        gateway_stats::MOST_SESSIONS
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_connection_reads_a_line_each() {
        let seconds = Duration::from_secs;
        let mut health = Health {
            sessions: 2,
            ..Health::default()
        };
        assert_eq!(
            words(&health, Some(seconds(5)), Some(Duration::from_millis(40))),
            "Connected for: 5 s\nPing: 40 ms\nNew sessions this hour: 2/10"
        );
        health.next = Some(seconds(9));
        health.dropped = Some((seconds(3), Drop::Closed(4000)));
        assert_eq!(
            words(&health, None, Some(Duration::from_millis(40))),
            "Not connected, next try in: 9 s\n\
             Last drop: 3 s ago (Discord closed it, code 4000)\n\
             New sessions this hour: 2/10"
        );
    }
}
