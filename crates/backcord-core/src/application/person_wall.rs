//! The media wall of one person's files and links (`media_wall.rs`): what
//! they sent in a DM, or in the whole of one server, by their id. One place
//! at a time, as Discord's search goes; nothing is asked while it's closed.

use super::*;

/// Whose files and links the wall shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WallPerson {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
}

/// Where someone's are searched for: `place` itself if it's a DM or a
/// server, and a channel's whole server.
pub(super) fn searched(place: &str) -> String {
    match discord::parse_room(place) {
        Some((guild, _)) if guild != discord::DM_GUILD => discord::server_id(guild),
        _ => place.to_owned(),
    }
}

impl Application {
    /// Opens the wall of what `person` sent in `place`, a DM, a server or a
    /// channel of it, from the newest.
    pub(super) fn open_person_wall(&mut self, place: String, person: WallPerson) -> Vec<Effect> {
        let discords =
            discord::parse_room(&place).is_some() || discord::parse_server(&place).is_some();
        // By id alone: a name could be another's, or say more to the search.
        let known = !person.id.is_empty() && person.id.bytes().all(|byte| byte.is_ascii_digit());
        if !discords || !known {
            return vec![];
        }
        let mut effects = self.close_media_wall();
        self.state.media_wall = Some(MediaWall {
            room: place,
            person: Some(person),
            ..MediaWall::default()
        });
        effects.extend(self.more_media_wall());
        effects
    }
}
