//! Saved replies with blanks in a room (`crate::saved_replies`): what fills
//! the blanks that fill themselves there.

use super::{Application, Compose};
use crate::{
    clock,
    network::Network,
    saved_replies::{self, Filled, Known},
};

impl Application {
    /// The saved reply `written` asks for in `room`, `/name` and what fills
    /// it, when it has blanks; none of one of Discord's built-in commands,
    /// which goes first.
    pub fn saved_reply(&self, room: &str, written: &str) -> Option<Filled> {
        if self.built_in_send(room, written).is_some() {
            return None;
        }
        saved_replies::saved(written, || self.known_blanks(room))
    }

    /// What's known in `room` of the blanks that fill themselves. A date and
    /// a time are Discord's timestamps there, which each reads in their own
    /// time zone.
    fn known_blanks(&self, room: &str) -> Known {
        let state = &self.state;
        let on_discord = Network::of(room) == Network::Discord;
        let now = clock::now_ms() / 1000;
        let (date, time) = if on_discord {
            (format!("<t:{now}:d>"), format!("<t:{now}:t>"))
        } else {
            (clock::day(now), clock::time(now))
        };
        let open = state.rooms.iter().find(|one| one.id == room);
        let replied = state.compose.get(room).map(|compose| match compose {
            Compose::Reply { author, .. } => author.clone(),
        });
        let partner = open.filter(|open| open.direct && open.person.is_some());
        Known {
            date: Some(date),
            time: Some(time),
            server: self.server_called(room),
            channel: open
                .filter(|open| !open.direct)
                .map(|open| open.name.clone()),
            me: state.account_name.clone().filter(|_| on_discord),
            name: replied.or_else(|| partner.map(|open| open.name.clone())),
        }
    }

    /// The name of the Discord server `room` is in.
    fn server_called(&self, room: &str) -> Option<String> {
        #[cfg(feature = "discord")]
        {
            let (guild, _) = crate::discord::parse_room(room)?;
            let snapshot = self.discord.as_ref()?;
            let server = snapshot.servers.iter().find(|server| server.id == guild)?;
            Some(server.name.clone())
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = room;
            None
        }
    }
}
